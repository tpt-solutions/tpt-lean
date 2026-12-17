#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Check the development environment, then run the same checks as CI: formatting, clippy and the
# workspace tests. Fails early, with a hint, when cargo, lake or a working elan install is missing.
#
#   scripts/dev-check.sh            everything (environment, fmt, clippy, tests)
#   scripts/dev-check.sh --quick    environment and fmt only
set -uo pipefail
quick=0
[[ "${1:-}" == "--quick" ]] && quick=1
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root" || exit 1
fail=0
tmp="$(mktemp -d "${TMPDIR:-/tmp}/dev-check.XXXXXX")"
say() { printf '%-12s %s\n' "$1" "$2"; }

if command -v cargo >/dev/null 2>&1; then
  say "cargo" "$(cargo --version)"
else
  say "cargo" "MISSING: install Rust with rustup (https://rustup.rs)"; exit 1
fi

if command -v lean >/dev/null 2>&1 && lean --version >/dev/null 2>&1; then
  say "lean" "$(lean --version 2>/dev/null | head -n1)"
else
  say "lean" "NOT WORKING: install elan, then set ELAN_HOME if it is not in the default place"
  if [[ -n "${ELAN_HOME:-}" && ! -d "$ELAN_HOME" ]]; then
    say "ELAN_HOME" "points at $ELAN_HOME, which does not exist; unset it or point it at the elan directory"
  fi
  fail=1
fi
if [[ -n "${ELAN_HOME:-}" ]]; then
  say "ELAN_HOME" "$ELAN_HOME"
fi
say "toolchain" "$(grep -m1 channel rust-toolchain.toml 2>/dev/null | tr -d ' ')"

if cargo fmt --all -- --check >/dev/null 2>&1; then
  say "fmt" "ok"
else
  say "fmt" "FAILED: run cargo fmt --all"; fail=1
fi

if [[ $quick -eq 0 && $fail -eq 0 ]]; then
  if cargo clippy --workspace --all-targets -- -D warnings >$tmp/clippy.log 2>&1; then
    say "clippy" "ok"
  else
    say "clippy" "FAILED (see the output below)"; tail -n 40 $tmp/clippy.log; fail=1
  fi
  if command -v cargo-deny >/dev/null 2>&1; then
    if cargo deny check licenses bans sources advisories >"$tmp/deny.log" 2>&1; then
      say "deny" "ok"
    else
      say "deny" "FAILED (see the output below)"; grep -E "^error" -A6 "$tmp/deny.log" | head -n 40; fail=1
    fi
  else
    say "deny" "skipped: install cargo-deny to run the CI license and advisory gate"
  fi
  if cargo test --workspace >$tmp/test.log 2>&1; then
    say "tests" "ok"
  else
    say "tests" "FAILED (see the output below)"; grep -E "FAILED|panicked" $tmp/test.log | head -n 20; fail=1
  fi
fi
exit $fail
