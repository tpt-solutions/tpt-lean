# SPDX-License-Identifier: MIT OR Apache-2.0
# Check the development environment, then run the same checks as CI: formatting, clippy and the
# workspace tests. Fails early, with a hint, when cargo, lean or a working elan install is missing.
#
#   scripts/dev-check.ps1            everything (environment, fmt, clippy, tests)
#   scripts/dev-check.ps1 -Quick     environment and fmt only
param([switch]$Quick)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$fail = $false
function Say($label, $text) { '{0,-12} {1}' -f $label, $text | Write-Host }

if (Get-Command cargo -ErrorAction SilentlyContinue) {
  Say 'cargo' (cargo --version)
} else {
  Say 'cargo' 'MISSING: install Rust with rustup (https://rustup.rs)'; exit 1
}

$lean = Get-Command lean -ErrorAction SilentlyContinue
$leanOk = $false
if ($lean) { & lean --version *> $null; $leanOk = ($LASTEXITCODE -eq 0) }
if ($leanOk) {
  Say 'lean' ((& lean --version) | Select-Object -First 1)
} else {
  Say 'lean' 'NOT WORKING: install elan, then set ELAN_HOME if it is not in the default place'
  if ($env:ELAN_HOME -and -not (Test-Path $env:ELAN_HOME)) {
    Say 'ELAN_HOME' "points at $($env:ELAN_HOME), which does not exist; unset it or point it at the elan directory"
  }
  $fail = $true
}
if ($env:ELAN_HOME) { Say 'ELAN_HOME' $env:ELAN_HOME }
$channel = (Select-String -Path rust-toolchain.toml -Pattern 'channel' | Select-Object -First 1).Line
Say 'toolchain' ($channel -replace '\s', '')

cargo fmt --all -- --check *> $null
if ($LASTEXITCODE -eq 0) { Say 'fmt' 'ok' } else { Say 'fmt' 'FAILED: run cargo fmt --all'; $fail = $true }

if (-not $Quick -and -not $fail) {
  cargo clippy --workspace --all-targets -- -D warnings *> "$env:TEMP\dev-check-clippy.log"
  if ($LASTEXITCODE -eq 0) { Say 'clippy' 'ok' } else { Say 'clippy' 'FAILED'; Get-Content "$env:TEMP\dev-check-clippy.log" -Tail 40; $fail = $true }
  if (Get-Command cargo-deny -ErrorAction SilentlyContinue) {
    cargo deny check licenses bans sources advisories *> "$env:TEMP\dev-check-deny.log"
    if ($LASTEXITCODE -eq 0) { Say 'deny' 'ok' } else { Say 'deny' 'FAILED'; Select-String -Path "$env:TEMP\dev-check-deny.log" -Pattern '^error' | Select-Object -First 20 | ForEach-Object { $_.Line }; $fail = $true }
  } else {
    Say 'deny' 'skipped: install cargo-deny to run the CI license and advisory gate'
  }
  cargo test --workspace *> "$env:TEMP\dev-check-test.log"
  if ($LASTEXITCODE -eq 0) { Say 'tests' 'ok' } else { Say 'tests' 'FAILED'; Select-String -Path "$env:TEMP\dev-check-test.log" -Pattern 'FAILED|panicked' | Select-Object -First 20 | ForEach-Object { $_.Line }; $fail = $true }
}
if ($fail) { exit 1 } else { exit 0 }
