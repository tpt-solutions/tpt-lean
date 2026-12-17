// SPDX-License-Identifier: MIT OR Apache-2.0
//! Proof drift: which declarations gained or lost `sorry` / `admit` between two git revisions.
//!
//! Both sides are read with `git show REV:PATH`, so the working tree is never touched. The count
//! is textual (see [`crate::sorry`]): it says where unfinished proofs appeared or went away, and
//! Lean remains the authority on whether a proof is complete. Only `sorry` and `admit` are
//! compared; a weakened statement with a finished proof is not reported.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use tpt_lean_adapter::runner::policy_with_timeout;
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
    pub ok: bool,
}

/// Compare `from` with `to` in the git repository at `repo`. Revisions are passed as argv, never
/// through a shell, and must look like plain revision names (`HEAD~1`, `origin/main`, a hash).
pub fn compare(repo: &Path, from: &str, to: &str) -> Result<DriftReport> {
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
    Ok(DriftReport {
        from: from.to_string(),
        to: to.to_string(),
        files_compared: files.len(),
        weakened,
        improved,
        ok,
    })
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
}
