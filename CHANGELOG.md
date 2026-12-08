# Change Log

<!-- next-header -->

## [Unreleased] - ReleaseDate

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
