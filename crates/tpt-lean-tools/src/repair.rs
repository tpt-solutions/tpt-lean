// SPDX-License-Identifier: MIT OR Apache-2.0
//! Verified repair of `sorry` and `admit`: try candidate tactics at each unfinished proof and keep
//! only the ones Lean accepts.
//!
//! A candidate replaces one `sorry` (or `admit`). It is kept when Lean reports no new errors, no
//! new `sorry` warnings, and the file has fewer `sorry`/`admit` tokens than before. Lean is the
//! only checker; the tactic list is a guess, and a closed goal is reported as Lean's verdict on
//! the candidate, nothing more. Candidates are checked in one warm `lake serve` session when it can
//! start (about 0.2 s per candidate after a few seconds of startup), and with one `lean` run each
//! otherwise. Nothing is written by this module; the caller decides whether to save
//! [`RepairReport::patched`].

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use std::time::{Duration, Instant};

use tpt_lean_adapter::diagnostics::{Diagnostic, Severity};
use tpt_lean_adapter::lsp::{server_command, LspClient};
use tpt_lean_adapter::{execute, Command, Toolchain};
use tpt_lean_core::policy::{CancelToken, ProcessPolicy};
use tpt_lean_core::{Error, ErrorCode, Result};

use crate::sorry::hits_in_source;

/// Tactics tried in order at each hole. Cheap and available without Mathlib.
/// `simp?` and `exact?` ask Lean for a concrete tactic; repair then verifies that tactic instead.
pub const DEFAULT_TACTICS: &[&str] = &["rfl", "simp", "omega", "decide", "simp?", "exact?"];

#[derive(Debug, Clone)]
pub struct RepairOptions {
    pub tactics: Vec<String>,
    pub timeout_seconds: u64,
    /// Check candidates in one warm Lean language-server session (`lake serve`), which loads the
    /// imports once. Falls back to one `lean` run per candidate when the session cannot start.
    pub warm: bool,
}

impl Default for RepairOptions {
    fn default() -> Self {
        RepairOptions {
            tactics: DEFAULT_TACTICS.iter().map(|s| (*s).to_string()).collect(),
            timeout_seconds: 60,
            warm: true,
        }
    }
}

/// One hole that Lean accepted a tactic for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairItem {
    pub line: usize,
    pub column: usize,
    pub keyword: &'static str,
    pub declaration: Option<String>,
    /// The text put in place of the keyword, for example `rfl` or `by simp`.
    pub replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairReport {
    /// Project-relative path with forward slashes.
    pub file: String,
    /// `sorry` and `admit` tokens found before repair.
    pub holes: usize,
    pub closed: Vec<RepairItem>,
    /// `sorry` and `admit` tokens left after repair.
    pub remaining: usize,
    /// Lean runs spent on candidates.
    pub candidates_checked: usize,
    pub errors_before: usize,
    pub errors_after: usize,
    /// False when the repaired text has more Lean errors than the original.
    pub ok: bool,
    /// The repaired source. Not serialized; written only when the caller applies it.
    #[serde(skip)]
    pub patched: String,
}

/// Repair the file at `file` (absolute), reporting paths relative to the project as `file_rel`.
pub fn repair_file(
    toolchain: &Toolchain,
    project_root: &Path,
    file: &Path,
    file_rel: &str,
    opts: &RepairOptions,
    cancel: &CancelToken,
) -> Result<RepairReport> {
    let src = std::fs::read_to_string(file).map_err(|e| Error::from(e).with_path(file))?;
    repair_source(toolchain, project_root, file_rel, &src, opts, cancel)
}

/// Repair `src`, which is checked as if it were the file `file_rel` in `project_root`.
pub fn repair_source(
    toolchain: &Toolchain,
    project_root: &Path,
    file_rel: &str,
    src: &str,
    opts: &RepairOptions,
    cancel: &CancelToken,
) -> Result<RepairReport> {
    if toolchain.lean.is_none() {
        return Err(Error::new(
            ErrorCode::LeanNotFound,
            "lean not found; cannot repair",
        ));
    }
    if opts.tactics.is_empty() {
        return Err(Error::invalid("at least one tactic is needed"));
    }
    for t in &opts.tactics {
        if t.trim().is_empty() || t.contains('\n') {
            return Err(Error::invalid(format!("not a usable tactic: {t:?}")));
        }
    }
    let policy = tpt_lean_adapter::lean_policy(opts.timeout_seconds);
    let dir = scratch_dir(project_root)?;
    let mut checker = if opts.warm {
        Checker::start(toolchain, project_root, opts.timeout_seconds)
    } else {
        Checker::Cold
    };
    let result = run_repair(
        &mut checker,
        toolchain,
        project_root,
        &dir,
        file_rel,
        src,
        opts,
        &policy,
        cancel,
    );
    checker.finish();
    // Best-effort cleanup, as in verify.
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// How candidates are checked: in a warm language-server session, or one `lean` run each.
enum Checker {
    Warm {
        client: Box<LspClient>,
        /// Version of the last text sent. The server reports the version each result is for.
        version: i64,
        timeout: Duration,
    },
    Cold,
}

impl Checker {
    /// A warm session in `root`, or `Cold` when the server cannot start.
    fn start(toolchain: &Toolchain, root: &Path, timeout_seconds: u64) -> Checker {
        let (program, args) = match server_command(root, toolchain.lake.as_ref(), toolchain.lean.as_ref()) {
            Ok(cmd) => cmd,
            Err(_) => return Checker::Cold,
        };
        let timeout = Duration::from_secs(timeout_seconds.max(1));
        match LspClient::start(&program, &args, root, timeout) {
            Ok(client) => Checker::Warm {
                client: Box::new(client),
                version: 0,
                timeout,
            },
            Err(_) => Checker::Cold,
        }
    }

    /// Shut the session down, if there is one.
    fn finish(self) {
        if let Checker::Warm { client, timeout, .. } = self {
            client.shutdown(timeout);
        }
    }
}

/// Check one candidate. A warm session that fails part way is dropped, and the candidate is then
/// checked with `lean`, so an error in the session never changes the verdict.
#[allow(clippy::too_many_arguments)]
fn check(
    checker: &mut Checker,
    toolchain: &Toolchain,
    root: &Path,
    dir: &Path,
    text: &str,
    policy: &ProcessPolicy,
    cancel: &CancelToken,
) -> Result<Measured> {
    if let Checker::Warm {
        client,
        version,
        timeout,
    } = checker
    {
        *version += 1;
        match measure_warm(client, *version, *timeout, dir, text) {
            Ok(m) => return Ok(m),
            Err(_) => {
                let old = std::mem::replace(checker, Checker::Cold);
                old.finish();
            }
        }
    }
    measure(toolchain, root, dir, text, policy, cancel)
}

/// Check `text` in the warm session. Waits until the server has finished this exact version.
fn measure_warm(
    client: &mut LspClient,
    version: i64,
    timeout: Duration,
    dir: &Path,
    text: &str,
) -> Result<Measured> {
    let path = dir.join("candidate.lean");
    std::fs::write(&path, text).map_err(|e| Error::from(e).with_path(&path))?;
    let uri = client.sync_document(&path, text)?;
    let deadline = Instant::now() + timeout;
    let diags = loop {
        let fresh = client.published_version(&uri) == Some(version) && client.file_progress(&uri) == Some(0);
        if fresh {
            break client.published_diagnostics(&uri).unwrap_or_default();
        }
        if Instant::now() >= deadline {
            return Err(Error::new(
                ErrorCode::Timeout,
                "the warm Lean session did not finish a repair candidate in time",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // LSP severities: 1 error, 2 warning, 3 information (where `Try this:` appears).
    let mut errors = 0;
    let mut warned = 0;
    let mut suggestions = Vec::new();
    for d in &diags {
        let message = d["message"].as_str().unwrap_or("");
        match d["severity"].as_u64() {
            Some(1) => errors += 1,
            Some(2) if message.contains("sorry") => warned += 1,
            Some(3) => {
                if let Some(rest) = message.trim_start().strip_prefix("Try this:") {
                    let tactic = rest.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                    let tactic = strip_tag(tactic);
                    if !tactic.is_empty() {
                        suggestions.push(tactic.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    Ok(Measured {
        errors,
        warned,
        suggestions,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_repair(
    checker: &mut Checker,
    toolchain: &Toolchain,
    root: &Path,
    dir: &Path,
    file_rel: &str,
    src: &str,
    opts: &RepairOptions,
    policy: &ProcessPolicy,
    cancel: &CancelToken,
) -> Result<RepairReport> {
    let holes = hits_in_source(file_rel, src);
    let base = check(checker, toolchain, root, dir, src, policy, cancel)?;
    let errors_before = base.errors;
    let mut warned = base.warned;
    let mut errors = errors_before;
    let mut text = src.to_string();
    let mut unfinished = holes.len();
    let mut closed = Vec::new();
    let mut checked = 0usize;

    // Right to left: a repair changes only the text after its own position, so the offsets of the
    // holes still to visit stay valid.
    let mut order = holes.clone();
    order.sort_by_key(|h| std::cmp::Reverse((h.line, h.column)));
    for hole in &order {
        let Some(start) = byte_offset(&text, hole.line, hole.column) else {
            continue;
        };
        if !text[start..].starts_with(hole.keyword) {
            continue;
        }
        let end = start + hole.keyword.len();
        let tactic_pos = is_tactic_position(&text, start);
        for tactic in &opts.tactics {
            let replacement = if tactic_pos {
                tactic.clone()
            } else {
                format!("by {tactic}")
            };
            let candidate = splice(&text, start, end, &replacement);
            checked += 1;
            let m = check(checker, toolchain, root, dir, &candidate, policy, cancel)?;
            let cand_unfinished = hits_in_source(file_rel, &candidate).len();
            if accepts(&m, errors, warned, cand_unfinished, unfinished) {
                let (mut kept_text, mut kept_replacement, mut kept_measure) = (candidate, replacement, m);
                // `simp?` and `exact?` succeed with a suggestion. Keep the suggested tactic when
                // Lean accepts it; otherwise keep the `?` form, which Lean already accepted.
                if tactic.ends_with('?') {
                    if let Some(suggestion) = kept_measure.suggestions.first().cloned() {
                        let refined_replacement = if tactic_pos {
                            suggestion
                        } else {
                            format!("by {suggestion}")
                        };
                        let refined = splice(&text, start, end, &refined_replacement);
                        checked += 1;
                        let rm = check(checker, toolchain, root, dir, &refined, policy, cancel)?;
                        if accepts(&rm, errors, warned, cand_unfinished, unfinished) {
                            kept_text = refined;
                            kept_replacement = refined_replacement;
                            kept_measure = rm;
                        }
                    }
                }
                closed.push(RepairItem {
                    line: hole.line,
                    column: hole.column,
                    keyword: hole.keyword,
                    declaration: hole.declaration.clone(),
                    replacement: kept_replacement,
                });
                text = kept_text;
                errors = kept_measure.errors;
                warned = kept_measure.warned;
                unfinished = cand_unfinished;
                break;
            }
        }
    }
    Ok(RepairReport {
        file: file_rel.to_string(),
        holes: holes.len(),
        closed,
        remaining: unfinished,
        candidates_checked: checked,
        errors_before,
        errors_after: errors,
        ok: errors <= errors_before,
        patched: text,
    })
}

/// What Lean said about one candidate text.
struct Measured {
    errors: usize,
    warned: usize,
    /// Tactics from "Try this:" messages, in the order Lean gave them.
    suggestions: Vec<String>,
}

/// Tactics from Lean's "Try this:" suggestions. The suggestion is either on the same line or on
/// the indented line after it. Tags such as `[apply]` are dropped.
pub(crate) fn parse_suggestions(raw: &str) -> Vec<String> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(pos) = line.find("Try this:") else {
            continue;
        };
        let same_line = line[pos + "Try this:".len()..].trim();
        let text = if same_line.is_empty() {
            lines[i + 1..]
                .iter()
                .take_while(|l| l.starts_with(' ') || l.starts_with('\t'))
                .map(|l| l.trim())
                .find(|l| !l.is_empty())
                .unwrap_or("")
        } else {
            same_line
        };
        let text = strip_tag(text);
        if !text.is_empty() {
            found.push(text.to_string());
        }
    }
    found
}

/// `[apply] exact f x` becomes `exact f x`.
fn strip_tag(text: &str) -> &str {
    match text.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((tag, tail)) if !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphabetic()) => {
                tail.trim()
            }
            _ => text,
        },
        None => text,
    }
}

/// A candidate is kept when it adds no Lean errors, no `sorry` warnings, and fewer unfinished
/// `sorry`/`admit` tokens than the text it replaces.
fn accepts(m: &Measured, errors: usize, warned: usize, unfinished: usize, before: usize) -> bool {
    m.errors <= errors && m.warned <= warned && unfinished < before
}

/// `text` with the keyword at `start..end` replaced.
fn splice(text: &str, start: usize, end: usize, replacement: &str) -> String {
    format!("{}{}{}", &text[..start], replacement, &text[end..])
}

fn measure(
    toolchain: &Toolchain,
    root: &Path,
    dir: &Path,
    text: &str,
    policy: &ProcessPolicy,
    cancel: &CancelToken,
) -> Result<Measured> {
    let path = dir.join("candidate.lean");
    std::fs::write(&path, text).map_err(|e| Error::from(e).with_path(&path))?;
    let result = execute(
        toolchain,
        &Command::LeanCheck { file: path },
        Some(root),
        policy,
        cancel,
    )?;
    let out = &result.output;
    if out.timed_out || out.cancelled || out.memory_exceeded || out.output_truncated {
        return Err(Error::new(
            ErrorCode::Io,
            "lean did not finish checking a repair candidate; repair stopped",
        ));
    }
    let diags: &[Diagnostic] = &result.diagnostics;
    if out.exit_code != Some(0) && !diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::new(
            ErrorCode::Io,
            format!(
                "lean exited without a checkable result (exit {:?}): {}",
                out.exit_code,
                out.stderr.trim().chars().take(300).collect::<String>()
            ),
        ));
    }
    let errors = diags.iter().filter(|d| d.severity == Severity::Error).count();
    let warned = diags
        .iter()
        .filter(|d| d.severity == Severity::Warning && d.message.contains("sorry"))
        .count();
    // The adapter's parser keeps only `file:line:col:` diagnostics. `exact?` prints its
    // "Try this:" suggestion without a position, so read the raw output as well.
    let suggestions = parse_suggestions(&format!("{}\n{}", out.stdout, out.stderr));
    Ok(Measured {
        errors,
        warned,
        suggestions,
    })
}

/// Byte offset of a 1-based line and character column.
pub(crate) fn byte_offset(text: &str, line: usize, column: usize) -> Option<usize> {
    if line == 0 || column == 0 {
        return None;
    }
    let mut base = 0usize;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i + 1 == line {
            let n = column - 1;
            return l
                .char_indices()
                .nth(n)
                .map(|(off, _)| base + off)
                .or_else(|| (l.chars().count() == n).then_some(base + l.len()));
        }
        base += l.len();
    }
    None
}

/// Whether the hole at `start` is in tactic position (a tactic replaces it as-is), or in term
/// position (it needs `by tactic`). Decided from the text before it, not by parsing.
pub(crate) fn is_tactic_position(text: &str, start: usize) -> bool {
    let prefix = text[..start].trim_end();
    if ends_with_word(prefix, "by") || prefix.ends_with('·') || prefix.ends_with(';') {
        return true;
    }
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent_here = text[line_start..start].chars().take_while(|c| *c == ' ').count();
    let alone = text[line_start..start].trim().is_empty();
    if !alone {
        return false;
    }
    // Alone on its line: a tactic when the previous non-blank line is at the same indentation
    // and does not open a term with `:=`.
    let Some(prev) = prefix.lines().last() else {
        return false;
    };
    let indent_prev = prev.chars().take_while(|c| *c == ' ').count();
    indent_prev == indent_here && !prev.trim_end().ends_with(":=")
}

fn ends_with_word(text: &str, word: &str) -> bool {
    text.strip_suffix(word).is_some_and(|rest| {
        rest.chars()
            .last()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'))
    })
}

fn scratch_dir(project_root: &Path) -> Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = project_root
        .join(".tpt-lean")
        .join("tmp")
        .join(format!("repair-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| Error::from(e).with_path(&dir))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_use_characters_and_one_based_columns() {
        let t = "αβ sorry\nx sorry\n";
        // "αβ " is 3 chars, 5 bytes ("α" and "β" are 2 bytes each).
        assert_eq!(byte_offset(t, 1, 4), Some(5));
        assert_eq!(&t[5..10], "sorry");
        assert_eq!(byte_offset(t, 2, 3), Some(t.find("\nx").unwrap() + 1 + 2));
        assert_eq!(byte_offset(t, 9, 1), None);
        assert_eq!(byte_offset(t, 1, 0), None);
    }

    #[test]
    fn reads_try_this_suggestions_with_and_without_tags() {
        let raw = "Try this:\n  [apply] exact Nat.add_comm a b\n";
        assert_eq!(parse_suggestions(raw), vec!["exact Nat.add_comm a b"]);
        let same = "P.lean:1:0: info: Try this: simp only [List.mem_cons]";
        assert_eq!(parse_suggestions(same), vec!["simp only [List.mem_cons]"]);
        assert!(parse_suggestions("error: nothing here").is_empty());
    }

    #[test]
    fn term_and_tactic_positions() {
        let term = "theorem t : P := sorry";
        let at = term.find("sorry").unwrap();
        assert!(!is_tactic_position(term, at));

        let by = "theorem t : P := by sorry";
        assert!(is_tactic_position(by, by.find("sorry").unwrap()));

        let block = "theorem t : P := by\n  intro x\n  sorry";
        assert!(is_tactic_position(block, block.find("sorry").unwrap()));

        let term_line = "theorem t : P :=\n  sorry";
        assert!(!is_tactic_position(term_line, term_line.find("sorry").unwrap()));

        // "nearby" must not count as the keyword `by`.
        let word = "def nearby sorry";
        assert!(!is_tactic_position(word, word.find("sorry").unwrap()));
    }

    fn lean_toolchain() -> Option<Toolchain> {
        let tc = tpt_lean_adapter::discover_toolchain();
        if tc.lean.is_some() {
            Some(tc)
        } else {
            None
        }
    }

    #[test]
    fn closes_a_trivial_hole_and_keeps_the_rest() {
        let Some(tc) = lean_toolchain() else { return };
        let root = std::env::temp_dir().join(format!("tpt-repair-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let src = "theorem two : 2 + 2 = 4 := sorry\n\ntheorem stuck : False := sorry\n";
        let opts = RepairOptions {
            tactics: vec!["rfl".into()],
            timeout_seconds: 120,
            warm: true,
        };
        let r = repair_source(&tc, &root, "T.lean", src, &opts, &CancelToken::new()).unwrap();
        assert_eq!(r.holes, 2, "{r:?}");
        assert_eq!(r.closed.len(), 1, "{r:?}");
        assert_eq!(r.closed[0].declaration.as_deref(), Some("two"));
        assert_eq!(r.closed[0].replacement, "by rfl");
        assert_eq!(r.remaining, 1);
        assert!(r.ok, "{r:?}");
        assert!(
            r.patched.contains("theorem two : 2 + 2 = 4 := by rfl"),
            "{}",
            r.patched
        );
        assert!(
            r.patched.contains("theorem stuck : False := sorry"),
            "{}",
            r.patched
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn warm_and_cold_checking_agree() {
        let Some(tc) = lean_toolchain() else { return };
        let root = std::env::temp_dir().join(format!("tpt-repair-warm-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let src = "theorem two : 2 + 2 = 4 := sorry\n\ntheorem stuck : False := sorry\n";
        let mut results = Vec::new();
        for warm in [true, false] {
            let opts = RepairOptions {
                tactics: vec!["rfl".into(), "simp?".into()],
                timeout_seconds: 120,
                warm,
            };
            let r = repair_source(&tc, &root, "T.lean", src, &opts, &CancelToken::new()).unwrap();
            results.push((
                r.patched.clone(),
                r.closed.len(),
                r.remaining,
                r.candidates_checked,
            ));
        }
        assert_eq!(results[0], results[1], "warm and cold disagree");
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn warm_session_stays_warm_across_candidates() {
        let Some(tc) = lean_toolchain() else { return };
        let root = std::env::temp_dir().join(format!("tpt-repair-stay-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dir = scratch_dir(&root).unwrap();
        let policy = tpt_lean_adapter::lean_policy(120);
        let mut checker = Checker::start(&tc, &root, 120);
        if !matches!(checker, Checker::Warm { .. }) {
            // The server could not start here; the cold path is tested elsewhere.
            return;
        }
        for text in [
            "theorem a : 1 = 1 := by rfl\n",
            "theorem b : 1 = 2 := by rfl\n",
            "theorem c : 2 = 2 := by rfl\n",
        ] {
            let m = check(&mut checker, &tc, &root, &dir, text, &policy, &CancelToken::new()).unwrap();
            let expect = usize::from(text.contains("1 = 2"));
            assert_eq!(m.errors, expect, "{text}");
            assert!(
                matches!(checker, Checker::Warm { .. }),
                "session fell back to cold runs"
            );
        }
        checker.finish();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&root);
    }
}
