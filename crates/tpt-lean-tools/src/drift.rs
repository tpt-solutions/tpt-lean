// SPDX-License-Identifier: MIT OR Apache-2.0
//! Proof drift: which declarations gained or lost `sorry` / `admit` between two git revisions.
//!
//! Two checks, both against `git show REV:PATH` so the working tree is never touched:
//!
//! * Unfinished proofs (always): a textual count of `sorry` and `admit` (see [`crate::sorry`]). It
//!   says where unfinished proofs appeared or went away; Lean remains the authority on whether a
//!   proof is complete.
//! * Statements (with [`compare_with_statements`]): Lean's elaborated statement of each
//!   declaration, from the sidecar, at both revisions. A declaration that gained a hypothesis is
//!   reported as weakened: it now needs more to hold. A changed conclusion or other changed
//!   hypotheses are listed for review, because a syntactic comparison cannot tell whether the new
//!   statement is weaker or merely different. A declaration that disappeared is listed for review.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tpt_lean_adapter::runner::policy_with_timeout;
use tpt_lean_adapter::sidecar::SidecarStatement;
use tpt_lean_core::policy::CancelToken;
use tpt_lean_core::{Error, ErrorCode, Result};

use crate::sorry::hits_in_source;

const GIT_TIMEOUT_SECS: u64 = 60;

/// One declaration whose `sorry`/`admit` count changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriftItem {
    /// Project-relative path with forward slashes.
    pub file: String,
    /// The declaration, or `null` for hits outside any declaration.
    pub declaration: Option<String>,
    pub before: usize,
    pub after: usize,
}

/// One declaration whose statement changed between the two revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatementChange {
    pub file: String,
    pub declaration: String,
    /// `added_hypothesis` (weakened), `changed_conclusion`, `changed_hypotheses`, or `removed`.
    pub change: String,
    pub before: Option<SidecarStatement>,
    pub after: Option<SidecarStatement>,
}

/// The statement comparison: what Lean elaborated at each revision, per declaration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StatementDrift {
    /// Declarations present at both revisions, whose statements were compared.
    pub declarations_compared: usize,
    /// Declarations that gained a hypothesis. A non-empty list makes the report not `ok`.
    pub weakened: Vec<StatementChange>,
    /// Changed conclusions, changed hypotheses, and removed declarations, for a person to review.
    pub review: Vec<StatementChange>,
    /// Changed files that could not be elaborated at one of the two revisions, with the reason.
    /// Their statements are not compared, so the report is not `ok` while this is non-empty.
    pub unavailable: Vec<String>,
}

/// The result of comparing two revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DriftReport {
    pub from: String,
    pub to: String,
    /// `.lean` files that differ between the two revisions.
    pub files_compared: usize,
    /// Declarations that gained unfinished proofs. A non-empty list makes `ok` false.
    pub weakened: Vec<DriftItem>,
    /// Declarations that lost unfinished proofs.
    pub improved: Vec<DriftItem>,
    /// Present when the statement check ran (see [`compare_with_statements`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statements: Option<StatementDrift>,
    pub ok: bool,
}

/// Lean's statements for one file: given a path to a copy of the file, returns its declarations.
pub type StatementSource<'a> = &'a dyn Fn(&Path) -> Result<Vec<SidecarStatement>>;

/// Compare `from` with `to` in the git repository at `repo`, by unfinished proofs only. Revisions
/// are passed as argv, never through a shell, and must look like plain revision names (`HEAD~1`,
/// `origin/main`, a hash).
pub fn compare(repo: &Path, from: &str, to: &str) -> Result<DriftReport> {
    compare_text(repo, from, to).map(|(report, _)| report)
}

/// [`compare`], plus the statement check. `statements` elaborates a copy of one file at each
/// revision (see the CLI, which runs the sidecar with the project's search path).
pub fn compare_with_statements(
    repo: &Path,
    from: &str,
    to: &str,
    statements: StatementSource<'_>,
) -> Result<DriftReport> {
    let (mut report, files) = compare_text(repo, from, to)?;
    let drift = statement_drift(repo, from, to, &files, statements)?;
    report.ok = report.ok && drift.weakened.is_empty() && drift.unavailable.is_empty();
    report.statements = Some(drift);
    Ok(report)
}

fn compare_text(repo: &Path, from: &str, to: &str) -> Result<(DriftReport, Vec<String>)> {
    validate_rev(from)?;
    validate_rev(to)?;
    let changed = git(
        repo,
        &[
            "diff",
            "--name-only",
            "--diff-filter=ACMRTD",
            from,
            to,
            "--",
            "*.lean",
        ],
    )?;
    let files: Vec<&str> = changed.lines().map(str::trim).filter(|l| !l.is_empty()).collect();

    // (file, declaration) -> (before, after)
    let mut counts: BTreeMap<(String, Option<String>), (usize, usize)> = BTreeMap::new();
    for file in &files {
        for (is_after, rev) in [(false, from), (true, to)] {
            let src = show(repo, rev, file)?;
            for hit in hits_in_source(file, &src) {
                let entry = counts
                    .entry((file.to_string(), hit.declaration))
                    .or_insert((0, 0));
                if is_after {
                    entry.1 += 1;
                } else {
                    entry.0 += 1;
                }
            }
        }
    }

    let mut weakened = Vec::new();
    let mut improved = Vec::new();
    for ((file, declaration), (before, after)) in counts {
        let item = DriftItem {
            file,
            declaration,
            before,
            after,
        };
        if after > before {
            weakened.push(item);
        } else if before > after {
            improved.push(item);
        }
    }
    let ok = weakened.is_empty();
    let report = DriftReport {
        from: from.to_string(),
        to: to.to_string(),
        files_compared: files.len(),
        weakened,
        improved,
        statements: None,
        ok,
    };
    Ok((report, files.iter().map(|f| (*f).to_string()).collect()))
}

/// Elaborate each changed file at both revisions and compare the statements by declaration name.
fn statement_drift(
    repo: &Path,
    from: &str,
    to: &str,
    files: &[String],
    statements: StatementSource<'_>,
) -> Result<StatementDrift> {
    static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let scratch = std::env::temp_dir().join(format!("tpt-drift-scratch-{}-{run}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let mut drift = StatementDrift::default();
    for file in files {
        let before = elaborate_rev(repo, from, file, &scratch, "from", statements);
        let after = elaborate_rev(repo, to, file, &scratch, "to", statements);
        match (before, after) {
            (Ok(before), Ok(after)) => compare_statements(file, &before, &after, &mut drift),
            (Err(e), _) | (_, Err(e)) => drift.unavailable.push(format!("{file}: {e}")),
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(drift)
}

/// Write `file` as it is at `rev` under `scratch` and elaborate that copy. A file absent at `rev`
/// (added or deleted in the range) has no declarations there.
fn elaborate_rev(
    repo: &Path,
    rev: &str,
    file: &str,
    scratch: &Path,
    side: &str,
    statements: StatementSource<'_>,
) -> Result<Vec<SidecarStatement>> {
    let text = show(repo, rev, file)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let path: PathBuf = scratch.join(side).join(file);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::from(e).with_path(parent))?;
    }
    std::fs::write(&path, text).map_err(|e| Error::from(e).with_path(&path))?;
    statements(&path)
}

/// Classify each declaration present at both revisions, or removed, into `drift`.
fn compare_statements(
    file: &str,
    before: &[SidecarStatement],
    after: &[SidecarStatement],
    drift: &mut StatementDrift,
) {
    let before: BTreeMap<&str, &SidecarStatement> = before.iter().map(|s| (s.name.as_str(), s)).collect();
    let after: BTreeMap<&str, &SidecarStatement> = after.iter().map(|s| (s.name.as_str(), s)).collect();
    for (name, old) in &before {
        let change = |kind: &str, new: Option<&SidecarStatement>| StatementChange {
            file: file.to_string(),
            declaration: (*name).to_string(),
            change: kind.to_string(),
            before: Some((*old).clone()),
            after: new.cloned(),
        };
        match after.get(name) {
            None => drift.review.push(change("removed", None)),
            Some(new) => {
                drift.declarations_compared += 1;
                if new.hypotheses.len() > old.hypotheses.len() {
                    drift.weakened.push(change("added_hypothesis", Some(new)));
                } else if new.hypotheses == old.hypotheses && new.conclusion == old.conclusion {
                    // Unchanged statement.
                } else if new.conclusion != old.conclusion {
                    drift.review.push(change("changed_conclusion", Some(new)));
                } else {
                    drift.review.push(change("changed_hypotheses", Some(new)));
                }
            }
        }
    }
}

/// `git show REV:PATH`. A file that does not exist at `REV` (added or deleted in the range) is
/// empty on that side.
fn show(repo: &Path, rev: &str, file: &str) -> Result<String> {
    let policy = policy_with_timeout(GIT_TIMEOUT_SECS);
    let args = vec!["show".to_string(), format!("{rev}:{file}")];
    let out = tpt_lean_adapter::run(Path::new("git"), &args, Some(repo), &policy, &CancelToken::new())?;
    if out.timed_out {
        return Err(Error::new(
            ErrorCode::Timeout,
            format!("git show {rev}:{file} timed out"),
        ));
    }
    if out.success() {
        Ok(out.stdout)
    } else {
        Ok(String::new())
    }
}

fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let policy = policy_with_timeout(GIT_TIMEOUT_SECS);
    let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let out = tpt_lean_adapter::run(Path::new("git"), &args, Some(repo), &policy, &CancelToken::new())?;
    if out.timed_out {
        return Err(Error::new(
            ErrorCode::Timeout,
            format!("git {} timed out", args[0]),
        ));
    }
    if !out.success() {
        return Err(Error::new(
            ErrorCode::InvalidArgument,
            format!("git {} failed: {}", args[0], out.stderr.trim()),
        )
        .with_path(repo));
    }
    Ok(out.stdout)
}

/// A revision name, not an option: no leading `-`, and only characters git uses in names.
pub fn validate_rev(rev: &str) -> Result<()> {
    let ok = !rev.is_empty()
        && !rev.starts_with('-')
        && rev
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '~' | '^' | '-' | '@'));
    if ok {
        Ok(())
    } else {
        Err(Error::invalid(format!("not a plain git revision: {rev:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as StdCommand;

    fn git_in(repo: &Path, args: &[&str]) {
        let out = StdCommand::new("git")
            .args(args)
            .current_dir(repo)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn repo_with_history(tag: &str) -> Option<std::path::PathBuf> {
        if StdCommand::new("git").arg("--version").output().is_err() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("tpt-drift-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git_in(&dir, &["init", "-q"]);
        std::fs::write(
            dir.join("A.lean"),
            "theorem a : True := sorry\n\ntheorem b : True := trivial\n",
        )
        .unwrap();
        git_in(&dir, &["add", "."]);
        git_in(&dir, &["commit", "-q", "-m", "one"]);
        Some(dir)
    }

    #[test]
    fn reports_weakened_and_improved_declarations() {
        let Some(dir) = repo_with_history("both") else {
            return;
        };
        // Close `a`, add a new sorry to `b`.
        std::fs::write(
            dir.join("A.lean"),
            "theorem a : True := trivial\n\ntheorem b : True := sorry\n",
        )
        .unwrap();
        git_in(&dir, &["commit", "-qam", "two"]);
        let r = compare(&dir, "HEAD~1", "HEAD").unwrap();
        assert!(!r.ok);
        assert_eq!(r.files_compared, 1);
        assert_eq!(r.weakened.len(), 1, "{r:?}");
        assert_eq!(r.weakened[0].declaration.as_deref(), Some("b"));
        assert_eq!((r.weakened[0].before, r.weakened[0].after), (0, 1));
        assert_eq!(r.improved.len(), 1, "{r:?}");
        assert_eq!(r.improved[0].declaration.as_deref(), Some("a"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_change_is_ok() {
        let Some(dir) = repo_with_history("same") else {
            return;
        };
        let r = compare(&dir, "HEAD", "HEAD").unwrap();
        assert!(r.ok);
        assert_eq!(r.files_compared, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_option_like_revisions() {
        assert!(validate_rev("--output=x").is_err());
        assert!(validate_rev("origin/main").is_ok());
        assert!(validate_rev("HEAD~2").is_ok());
        assert!(validate_rev("a b").is_err());
    }
    /// A stand-in for the sidecar: each line is `name | hyp ; hyp | conclusion`.
    fn fake_statements(path: &Path) -> Result<Vec<SidecarStatement>> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let parts: Vec<&str> = l.split('|').map(str::trim).collect();
                SidecarStatement {
                    name: parts[0].to_string(),
                    kind: "theorem".into(),
                    hypotheses: parts[1]
                        .split(';')
                        .map(str::trim)
                        .filter(|h| !h.is_empty())
                        .map(String::from)
                        .collect(),
                    conclusion: parts[2].to_string(),
                }
            })
            .collect())
    }

    #[test]
    fn statement_changes_are_classified() {
        let Some(dir) = repo_with_history("stmt") else {
            return;
        };
        // Start from a file with three declarations; the next commit weakens one, changes another's
        // conclusion, and removes a third.
        std::fs::write(dir.join("A.lean"), "keep | p | p\nweaken | p | q\ngone | p | r\n").unwrap();
        git_in(&dir, &["commit", "-qam", "stmts"]);
        std::fs::write(
            dir.join("A.lean"),
            "keep | p | p\nweaken | p ; s | q\nretarget | p | t\n",
        )
        .unwrap();
        git_in(&dir, &["commit", "-qam", "stmts two"]);
        let r = compare_with_statements(&dir, "HEAD~1", "HEAD", &fake_statements).unwrap();
        let ok = r.ok;
        let st = r.statements.expect("statement check ran");
        assert_eq!(st.declarations_compared, 2, "{st:?}");
        assert_eq!(st.weakened.len(), 1, "{st:?}");
        assert_eq!(st.weakened[0].declaration, "weaken");
        assert_eq!(st.weakened[0].change, "added_hypothesis");
        let kinds: Vec<(&str, &str)> = st
            .review
            .iter()
            .map(|c| (c.declaration.as_str(), c.change.as_str()))
            .collect();
        assert!(kinds.contains(&("gone", "removed")), "{kinds:?}");
        // `weaken` changed its conclusion too; it is reported as weakened, not as a review item.
        assert!(!kinds.iter().any(|(d, _)| *d == "weaken"), "{kinds:?}");
        assert!(!ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_conclusion_is_for_review_not_weakened() {
        let Some(dir) = repo_with_history("concl") else {
            return;
        };
        std::fs::write(dir.join("A.lean"), "t | p | p\n").unwrap();
        git_in(&dir, &["commit", "-qam", "one"]);
        std::fs::write(dir.join("A.lean"), "t | p | q\n").unwrap();
        git_in(&dir, &["commit", "-qam", "two"]);
        let r = compare_with_statements(&dir, "HEAD~1", "HEAD", &fake_statements).unwrap();
        let ok = r.ok;
        let st = r.statements.unwrap();
        assert!(st.weakened.is_empty(), "{st:?}");
        assert_eq!(st.review.len(), 1);
        assert_eq!(st.review[0].change, "changed_conclusion");
        assert!(ok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
