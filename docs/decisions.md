# Decisions

Open questions from `todo.md` that need a maintainer decision, or that were decided not to be
built yet. Each entry says what was found, what is recommended, and what would change the answer.
A recommendation is not a decision: nothing here is implemented unless it says so.

## Decided: do not implement now

### Native `.olean` / `.ilean` reader
- **Status:** deferred. No reader is built.
- **Why:** the `.olean` format is internal to each Lean release and is not documented for
  external readers. The Lean sidecar (`lean/tpt-lean-sidecar`) gives declarations, types, goals
  and docstrings through Lean's own API, which is stable across the two tested releases.
- **Revisit when:** Lean publishes a stable reader, or the sidecar cannot give a needed fact.

### Compile-time estimate for imports
- **Status:** done in a narrower form. `imports --cost --timed` measures each direct import
  with one `lean` run. There is no model that predicts compile time without running Lean.

## Needs a maintainer decision

### Windows job objects and LSP memory cap (todo: process limits)
- **Found:** Windows process limits need job objects, which need `unsafe` FFI. The workspace sets
  `unsafe_code = "forbid"`.
- **Options:** (a) keep the policy and keep the sampling watchdog (current behaviour); (b) allow
  `unsafe` in one small module with `#[allow(unsafe_code)]` and a review, for hard memory caps.
- **Recommendation:** (a) until a user reports a runaway Lean process. The watchdog already kills
  the process tree on timeout and memory overrun, just later.

### Cache-hit build under 200 ms
- **Found:** a cache hit still runs Lake (about 1.1 s here). Skipping Lake on a hit would mean
  trusting the cache key over Lake's own dependency tracking.
- **Options:** (a) keep Lake as the authority and accept the time; (b) skip Lake when the key
  matches and Lake's build directory is unchanged.
- **Recommendation:** (a). The project's rule is that Lean stays the source of truth.

### Cached diagnostics and goals in the index
- **Found:** the index stores diagnostics per file hash, but a file's hash does not cover its
  imports, so a cached diagnostic can be stale after an imported file changes.
- **Options:** key the cache on the import closure (as the build cache does), or leave it unused.
- **Recommendation:** key on the import closure before wiring it into `check`.

### Publishing and packaging
- **Items:** publish crates to crates.io; prebuilt binaries on GitHub Releases; winget, Homebrew
  and Scoop submission; publish the npm WASM package; publish the VS Code extension.
- **Needs:** account owners and a release date. The first tag (`v0.1.0`) is the precondition for
  all of them and is deferred by the maintainer.
- **Blocked in this environment:** marketplace, crates.io and npm accounts.

### Which client languages to generate
- **Done:** TypeScript (`clients/typescript`, generated from the schemas, type-checked with
  `tsc --strict`, runtime-tested with Node 22).
- **Decide:** whether to generate Python or Go clients. Each needs a generator and a test.

### Mathlib-derived prebuilt indexes and attribution
- **Status:** deferred. Shipping any index built from Mathlib needs a review of Mathlib's
  attribution requirements. No such index is shipped.

## Verified environment limits

- **CI on GitHub** (Windows, Linux, macOS jobs; benchmarks; lean-integration): workflows are
  written and checked locally, but have never run on GitHub. This needs a push.
- **Go with cgo:** needs a MinGW-compatible toolchain for the MSVC-built library. Only clang
  with the MSVC import library is available here. The Go tests run without cgo and pass; the C
  harness builds with clang and passes.
- **Linux and macOS shared library:** only the Windows build is verified locally.
