# Change Log

<!-- next-header -->

## [Unreleased] - ReleaseDate

### Added

- M3: `engine` backend (`crates/minirehs-engine`) — a Teddy-style pure-Rust u64
  bit-parallel multi-literal prefilter (single pass, first-byte quick-check and
  per-byte short-circuit; a length group beyond 64 literals is split across
  tables with the global literal id carried per bit), a scalar Aho-Corasick
  reference executor (tier 3 fallback and cross-path differential oracle), and
  neighborhood-window verification: a pattern that is bounded-width, carries no
  zero-width assertion and cannot match the empty string is verified only inside
  the window around its literal hits (conservative head/tail bounds walked over
  the parsed HIR), all other patterns over the whole input. The exact hit set
  still comes from the shared `regex` matcher, so the engine is byte-identical to
  the stdlib oracle. `Options::with_backend(Backend::Engine)` is now accepted
  (previously `Error::BackendNotImplemented`).
- Differential test `tests/engine_diff.rs` (three-backend: engine vs mvs vs
  stdlib, both reporting modes, windowed/non-windowable/word-boundary/anchored/
  case-insensitive rule sets) and the engine unit differential tests (Teddy vs
  scalar Aho-Corasick cross-path, engine-vs-stdlib oracle, edge-clamped windows).
- `benches/throughput.rs` now covers the engine backend; `RUNTIME.md` records the
  M1 throughput table (all three backends) plus the engine's relative speedups on
  multi-literal / wide-bounded-context workloads.
- M2: `mvs` backend as the default (Glushkov bit-parallel NFA over a compressed
  rune alphabet, Aho-Corasick required-literal prefilter, existence fast-path
  with sentinel offsets, precise offsets via the shared `regex` matcher so hit
  sets are byte-identical to the stdlib oracle)
- `crates/minirehs-mvs` crate; `PatternInfo.anchored` now derived from parsed HIR
  for the mvs backend
- Differential test `tests/mvs_diff.rs` (mvs vs stdlib, both reporting modes,
  anchored/width/case/no-literal rule sets) and first criterion throughput
  benchmark `benches/throughput.rs` (baseline in `RUNTIME.md`)

## [0.1.0] - 2026.12.08

### Added

- M1: workspace with root crate `minirehs` (public API assembly) and
  `crates/minirehs-stdlib` (stdlib backend)
- Core model: `Group` (build/match_any/find/matched_indexes/
  matched_patterns/count/scan/patterns/patterns_info/len/info), `Options`
  builder (case_insensitive/dot_all/multiline/existence_only/
  with_min_literal_len/with_backend), `Match`, `PatternInfo` (expression +
  effective flags + conservative `Anchor` classification), `GroupInfo`,
  `match_any` one-shot
- stdlib backend: per-pattern `regex` crate matching (RE2 semantics),
  Go `FindAll*`-identical all-matches loop (including trailing empty matches),
  existence-only fast path (no offsets)
- Errors: `Error`/`Result` (thiserror) with pattern-indexed compile errors
- Tests: stdlib backend unit tests, public API integration tests, and a
  12-case differential test against the Go upstream stdlib backend
  (`tests/gooracle.rs`, static expected data in `tests/gooracle_data.rs`)
- README rewritten for the project

## [2022.10.10] - 2022.10.10

### Fixes

- Fix Bug
