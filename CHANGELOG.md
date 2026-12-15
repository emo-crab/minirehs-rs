# Change Log

<!-- next-header -->

## [Unreleased] - ReleaseDate

### Added

- M11: publish-readiness for the four-crate workspace (minirehs,
  minirehs-mvs, minirehs-engine, minirehs-per-pattern), all at version 0.1.0
  with a same-version/same-pace release policy. Root manifest and every
  sub-crate gained `description` / `license = "GPL-3.0-or-later"` / `repository` /
  `documentation` (docs.rs) / `keywords` / `categories` metadata; internal
  path dependencies now also carry `version = "0.1.1"` so `cargo publish`
  can resolve them from crates.io (the path declaration is stripped at
  publish time). Root `include` pruned: `crates/**/*.rs` no longer packed
  into the root tarball (the sub-crates are independent packages), while
  `tests/data/mitm_common81.json` (required by `include_str!` in
  tests/godiff.rs), `benches/**/*.rs` and the documented examples stay
  covered; LICENSE/README/IMAGE_FORMAT-adjacent docs included. Root
  tarball verification: no `.multica/`, AGENTS.md, `examples/rtest.rs`
  (Member debug probe, kept in git but excluded from the package and from
  rustfmt via `#![rustfmt::skip]`), no `target/` artifacts. Each sub-crate
  packages with `include = ["src/**/*.rs"]`. Downstream smoke test: the
  packaged sub-crates plus a root-package equivalent compiled and ran as
  an offline `cargo vendor` consumer (`match_any`/`find`/`count` correct).
  `cargo build` / `test --workspace` / `clippy --all-targets
  --all-features -D warnings` / `fmt --check` / `doc --no-deps` all green;
  `cargo package` for the three sub-crates green; root `cargo package`
  blocked only by the not-yet-published sub-crates on crates.io (expected
  pre-publish ordering: publish per-pattern first, then mvs/engine, then
  root). Package-name availability checked on crates.io on 2026-12-15:
  all four names free. README gained an install/dependencies section.
  No actual `cargo publish` performed.

### Changed

- M10: full documentation rewrite in the Go upstream's concise style.
  README.md, RUNTIME_PERFORMANCE.md, IMAGE_FORMAT.md rewritten; RUNTIME.md
  (an M3-era draft overlapping RUNTIME_PERFORMANCE.md) removed. Performance
  docs converge to one main table plus measurement口径 plus repro commands; the
  per-milestone A/B process notes (M7 rounds, M8/M9 stage data) stay in this
  CHANGELOG. Numbers
  re-verified against HEAD 6129981 on 2026-12-14 (Go driver fair/grbench/
  compile81 re-run; cargo bench go_compare/compile_store/per_pattern_baseline
  re-run): MITM81 match_any 2.43x / exist 1.61x / located 5.58x (test),
  synth located N300/500/1000 1.56x/1.52x/1.29x, mvs image 1407 B (v4 NFA
  segment), GetRequest compile 1073 ms. Contract section keeps the godiff
 口径 (valid UTF-8 byte-exact; rules 26/70 known divergence on invalid
  UTF-8), RE2 semantics and the ASCII-class difference note. Backends table
  updated to post-M9 state (mvs = AND-clause AC/Teddy-SIMD prefilter +
  bit-parallel NFA / shared-regex verification; engine = Teddy u64 prefilter +
  neighborhood window; per_pattern = per-pattern regex, the Go stdlibBackend
  counterpart). Image format doc aligned with v4. No code changed.

- M9: home-grown Teddy-style SIMD multi-literal prefilter kernel for the
  `mvs` backend (clean-room, `std::arch` intrinsics only: SSSE3 16-way /
  AVX2 32-way with runtime cpuid dispatch, scalar twin as the non-x86_64
  / feature-off fallback; no FFI, no C linkage). Literals are split by
  length into two disjoint pools: short (< 4 bytes) stay in
  aho-corasick, long (>= 4 bytes) go to the kernel (nibble-fingerprint
  16-bucket gate + prefix-2/3 bitmaps + exact confirm, byte-exact
  matcher). Pool-local literal ids map back to global ids at the marking
  layer (`ac_to_global` / `teddy.to_global`); clause-trigger semantics are
  unchanged and the merged event stream is byte-identical to a single
  full AC. A build-time applicability gate
  (`KERNEL_MAX_AVG_LEN = 32` on the long pool's average literal length)
  returns the whole group to full aho-corasick for long-literal
  rule sets (GetRequest4265: avg 62.2B, 4507/7265 literals >= 32B), where
  the kernel was measured -5x (its per-gate-pass 16-byte fold-hash
  confirm is pure cost on structured WAF payloads that AC already skips
  cheaply); the gate changes path selection only, never semantics. New
  `simd` cargo feature (default on) on minirehs-mvs. Result: the M8
  open item is closed -- synthetic-scale located N>=300 (test profile,
  same-session A/B vs Go upstream BenchmarkSyntheticScale on this host)
  now Rust >= Go: 344.7 / 278.7 / 224.5 MB/s vs Go 235.7 / 228.5 /
  222.2 (1.46x / 1.22x / 1.01x; M8 was 0.29-0.35x), with the
  prefilter ceiling raised from AC-only ~220 MB/s to ~700+ MB/s and
  verification still on the M8 bit-parallel NFA. Existing wins:
  same-session A/B vs M8 (de03159 worktree) shows MITM81
  match_any/exist/located 53.30 / 23.04 / 19.81 MB/s (M8: 54.44 / 22.18
  / 20.52) and GR4265 located HTTP912/Sparse16K/DenseHTTP16K/Zero16K
  11.7 / 206 / 7.35 / 23.2 MB/s (M8: 11.7 / 197 / 7.7 / 24.2) -- all
  within noise (the gated GR path is M8's exact full-AC path, kept
  inline in the event loop). Release profile re-measured, no
  regression (synth located 504 / 444 / 346 MB/s vs M8 190 / 173 /
  150). Correctness: godiff / mvs_diff / gooracle three-way
  differentials all green; SIMD paths byte-identical to the scalar twin
  (16 differential test groups incl. low-entropy, block boundaries,
  confirm-hash path); pool-mapping and gate regression tests added;
  three-platform `cargo check` (windows-gnu / apple-darwin /
  linux-musl) and `--no-default-features` builds pass. See
  RUNTIME_PERFORMANCE.md "M9" section for the full A/B tables and cost
  breakdown.

- M8: re-added a clean-room u64 bit-parallel Glushkov NFA to the `mvs`
  backend as the verification kernel for routable patterns (located
  full-match enumeration + existence fast-path), compiled from the exact
  HIR and stored in the image machine blob (format 3 -> 4,
  `IMAGE_FORMAT.md`; older images refused by version). This is an
  independent re-implementation (state-vector recurrence
  `active = ((grad prev-follow) union first) & reach[byte]`, leftmost
  non-overlap locator in the spirit of hyperscan LimEx / Go
  `nfa_find_loc`), not code reuse. Routing is conservative (compile-time):
  only patterns that contain a character class, are width-bounded, and are
  not case-folded-literal classes route to the NFA; pure literals (incl.
  bounded literal reps like `foo{2}`), unbounded reps (`*`/`+`/`{n,}`),
  case-folded-literal classes (`(?i)` single-letter `[uU]`), and all
  alternation/lookaround/unicode/non-ASCII constructs fall back to the
  shared `regex`. On the real rule sets the NFA routes 0/81 (MITM) and
  0/4265 (GetRequest) — a structural no-op there, so zero regression by
  construction — and N/N on the synthetic scale, where it is net-positive
  (located N500 +10%, N1000 +22% vs M7) by replacing per-candidate shared-
  `regex` full-match with a single NFA pass. Hit sets for routed patterns
  are byte-identical to the shared `regex` `find_iter` (leftmost
  non-overlap; on alternation-free classes leftmost-first ==
  leftmost-longest), covered by a three-way NFA-vs-regex-vs-Go differential
  group. The N>=300 synthetic located target (Rust >= Go, test profile) is
  NOT met: Rust 161-174 MB/s vs Go 500-576 MB/s (0.29-0.35x). A cost
  breakdown shows the gap is entirely in the aho-corasick prefilter
  (AC-only 220-230 MB/s is the ceiling; ~80% of scan time), not
  verification — M7 already exhausted the prefilter (OR->AND clauses) and
  marking paths to the same ceiling, and M8 confirms verification is no
  longer the bottleneck. The only remaining lever is an authorized
  std::arch SSE2/AVX2 (runtime cpuid + scalar fallback) or a home-grown
  LimEx-style merged-NFA SIMD prefilter, which is new-kernel work
  (aho-corasick has no stateful API to accelerate; must close ~2.5-3.6x
  while keeping all existing wins regression-free) and is reported as a
  follow-up stage for Member decision, not delivered here. See
  RUNTIME_PERFORMANCE.md "M8" section for the full A/B tables.

- M7 (round 4): the `mvs` prefilter changed from OR-of-required-literals to
  AND-of-clauses — each pattern's required literals are split into
  top-level-concatenation clauses and the pattern becomes a verification
  candidate only when every clause has at least one literal fire (literals
  inside a clause stay OR). On top-level-concatenated WAF rules this cuts
  candidates by 99%+ (HTTP912: ~1450 -> single digits per 912-byte record),
  so the shared-`regex` verification cost largely disappears. Hit sets are
  byte-identical to the OR version (godiff / mvs_diff / engine_diff all
  green). Marking bookkeeping (candidate set, clause-fired flags,
  per-literal offset ranges) moved into a thread-local scratch reused across
  scans, with a per-scan generation to disambiguate literal intervals, so
  repeated same-thread scans stop reallocating. For case-insensitive
  patterns a clause whose literals are all non-ASCII cannot be satisfied by
  the byte-level ASCII folding, so the whole pattern degrades to always-on
  (verified every scan; correctness preserved). The clause structure now
  lives in the image machine blob, so the mvs image format bumped 2 -> 3
  (`IMAGE_FORMAT.md`); older images are refused by version, not guessed at.
  Measured (located, `--profile test`, GetRequest4265): HTTP912 0.73 ->
  11.21 MB/s (0.19x -> 2.84x vs Go), DenseHTTP16K 2.43 -> 7.96 (0.76x ->
  2.49x), Zero16K 22.46 -> 21.70 (1.14x -> 1.11x), Sparse16K 174.38 ->
  204.65 (inside Go's own 135-228 noise band). Synthetic scale is
  unchanged in substance (N1000 102.54 MB/s, 0.20x vs Go): the remaining
  gap is per-candidate `regex` full-match throughput vs the Go C99 SIMD
  kernel, which the no-FFI pure-Rust red line cannot close.

- M7 (round 3): the Aho-Corasick event→candidate marking in the `mvs`
  backend was changed from per-`(event × pattern)` writes to
  per-literal dedup-then-expand, enabled only when the rule set is large
  (>256 patterns) and shares a literal with fan-out >= 8 (small rule sets
  keep the per-event path, so there is no regression). On dense large rule
  sets a short literal is shared by hundreds of rules (e.g. a 2-byte literal
  shared by 876 GetRequest rules), so a single scan wrote `present`/offset
  bookkeeping thousands of redundant times; deduping by literal removes that.
  Hit sets are byte-identical — only the marking overhead changes. Measured
  (located, `--profile test`, GetRequest4265): DenseHTTP16K 1.25 -> 2.43 MB/s
  (0.40x -> 0.76x vs Go) and Zero16K 19.36 -> 22.46 MB/s (0.98x -> 1.14x, now
  ahead of Go).

- M7: `mvs` backend reworked for the Go-upstream benchmark — the Glushkov
  bit-parallel NFA verification path was removed (measured ~4.4× slower than
  the shared `regex` matcher) and replaced with Aho-Corasick required-literal
  prefiltering plus shared-`regex`-matcher verification in a per-pattern
  neighborhood window. A byte (`&[u8]`) scan entry was added to `Group` /
  `MvsPlan` (`match_any_bytes` / `find_bytes` / `matched_indexes_bytes` /
  `count_bytes` / `scan_bytes`) so the benchmark scans identical bytes on
  both engines. Existence verification now uses a `find(..).is_some()`
  fast path (measured ~1.8× faster than `is_match` in `regex 1.13.2`) in
  both mvs and the per_pattern existence path. Compilation of the per-rule
  `regex` matchers is now a bounded thread pool (cap 4, matching the build
  resource convention; single rules inline) — the dominant cost at large
  rule sets: `Group::build` measured 91 → 48 ms (MITM 81, test) and 2003 →
  790 ms (GetRequest 4265, test). The mvs image machine blob
  changed form (literals + anchors + window, no NFA), so the image format
  bumped 1 → 2 (`IMAGE_FORMAT.md`); older images are refused, not guessed at.

- Backend rename `stdlib` → `per_pattern` (pure rename, zero behavior change):
  `Backend::Stdlib` → `Backend::PerPattern`, `StdlibError` →
  `PerPatternError`, crate `minirehs-stdlib` → `minirehs-per-pattern` (lib
  name `minirehs_per_pattern`). The name describes the behavior — every
  pattern is scanned fully over the whole input with no prefiltering (the Go
  upstream's Tier 4 per-pattern backend, documented as the Go upstream's
  `stdlibBackend` where the upstream is referenced). No `Stdlib` alias is
  kept: the public API surface is `PerPattern` only. The
  `Error::ImageUnsupported` backend string and the `rehs-image` CLI accept
  `per_pattern` now.

### Added

- M7: Go-upstream benchmark comparison (`benches/go_compare.rs`) over the
  two-side-compilable intersection rule sets (MITM 81, GetRequest 4265) and
  Go-sourced payloads, three semantics (`match_any` early-exit existence /
  `exist` report-all existence / `located` precise offsets) and two
  profiles (`--profile test` / `--profile release`), plus compile time.
  Headline (`--profile test`): Rust mvs beats Go mvs on the primary
  `match_any` caliber (2.31×, release 1.86×) and on `exist` (1.60× / 1.44×)
  and `located` (5.44× / 4.88×). `tests/godiff.rs` is the Go-stdlib (RE2)
  hit-set differential over the 81 rules × full corpus (byte-identical on
  valid UTF-8; rules 26/70 diverge only on invalid UTF-8 — a RE2-vs-`regex`
  engine difference, documented). Full tables, the honest slower-than-Go
  note on the `located` GetRequest/synth tiers, and repro commands are in
  `RUNTIME_PERFORMANCE.md` (「对比 Go 上游」 section).
- M5: README rewrite (template-free) and the per-pattern regex baseline
  benchmark
  - README rewritten from the M1-M4 deliverables: intro, backends table,
    quick start, `.rehs` image / disk cache / CLI usage, performance (real
    data from the benchmarks, reproducible), semantics (RE2, existence-only
    sentinels, pinned Go-vs-Rust unicode-class divergence), and engineering
    layout / differential testing / quality red lines. All cargo-generate
    template residue removed.
  - `benches/per_pattern_baseline.rs`: the "per-pattern regex" naive path
    (every rule precompiled once with `regex::Regex`, not timed for
    compilation, then one pass over the rules per scan with no
    prefiltering — primary `is_match` existence measure, secondary `find`
    exact-hit measure) vs the mvs / engine / per_pattern batch paths, over the
    committed 83-rule M4 WAF set and a 339-rule synthetic WAF set, on
    ~359KB and ~1.03MB payloads. Headline (`--profile test`, 2026-12-09):
    mvs existence 1.96x (83 rules) / 4.18x (339 rules) over the baseline;
    the per_pattern group path tracks the raw baseline (~1.0x); the precise-
    offset paths stay at or below the baseline (shared-matcher cost floor).
    Full tables, the scale curve and the boundary note (vs per-pattern
    `regex`, not vs the Go upstream) are in `RUNTIME_PERFORMANCE.md`.
  - `tests/baseline_diff.rs`: the baseline's hit sets (per-rule spans,
    existence set, total count) must equal the per_pattern backend's byte-for-
    byte over the 83-rule set.
- M4: compile-image persistence and the CLI toolchain
  - `.rehs` image format (`src/image`, documented in `IMAGE_FORMAT.md`): a
    versioned, CRC-checked, deflate-compressed (pure-Rust flate2 miniz backend)
    container of the compiled machine state + the pattern expressions
    verbatim; `Group::marshal_image()` / `Group::load_image()` round-trip a
    group byte-identically to a fresh build (the hit set is unchanged because
    the exact matcher is rebuilt from the stored expressions). Explicit
    `ImageIncompatible` (bad magic / unknown backend / unsupported version) and
    `ImageCorrupt` (bad CRC / lengths / machine blob) errors; old or foreign
    images are refused, never guessed at. The shared `regex` matcher is not
    serialized (the crate exposes no stable search-automaton serialization) and
    is rebuilt on load — see `RUNTIME_PERFORMANCE.md` for the cost breakdown.
  - Disk cache `Group::load_or_compile(dir, patterns, options)`: keyed by a
    FNV-1a-64 compile-identity hash; a miss compiles and writes atomically
    (temp file + fsync + rename), a corrupt entry falls back to recompiling
    and is replaced; a change to any expression, the pattern order, or any
    effective option misses the cache.
  - `rehs-image` CLI (`examples/rehs-image`, argh): `build` (JSON rules file →
    `.rehs`), `build --check` (verify a committed image against the current
    compiler), `scan` (load an image and scan an input / stdin).
  - `examples/embedded`: compile-time-embedded image (`include_bytes!`) with a
    generated `examples/rules.rehs` from `examples/embedded-patterns.json`.
- Tests: `tests/image_roundtrip.rs` (MarshalImage→LoadImage byte-identical for
  mvs + engine in both reporting modes and flag variants, per_pattern rejects
  images), `tests/image_cache.rs` (hit / corrupt fallback / identity miss /
  I/O error), `tests/image_errors.rs` (truncated / CRC / magic / version /
  backend-tag rejection, no panics).
- Benchmark `benches/compile_store.rs` (image compile vs load vs disk-cache-hit
  timing + image sizes); performance and cost-floor analysis documented in
  `RUNTIME_PERFORMANCE.md`; README rewritten for M4 (backends image-support
  table, image/cache/CLI usage, performance summary, dev layout).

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
  the stdlib oracle (the Go upstream's per-pattern backend).
  `Options::with_backend(Backend::Engine)` is now accepted
  (previously `Error::BackendNotImplemented`).
- Differential test `tests/engine_diff.rs` (three-backend: engine vs mvs vs
  per_pattern, both reporting modes, windowed/non-windowable/word-boundary/anchored/
  case-insensitive rule sets) and the engine unit differential tests (Teddy vs
  scalar Aho-Corasick cross-path, engine-vs-per_pattern oracle, edge-clamped windows).
- `benches/throughput.rs` now covers the engine backend; `RUNTIME.md` records the
  M1 throughput table (all three backends) plus the engine's relative speedups on
  multi-literal / wide-bounded-context workloads.
- M2: `mvs` backend as the default (Glushkov bit-parallel NFA over a compressed
  rune alphabet, Aho-Corasick required-literal prefilter, existence fast-path
  with sentinel offsets, precise offsets via the shared `regex` matcher so hit
  sets are byte-identical to the per_pattern oracle)
- `crates/minirehs-mvs` crate; `PatternInfo.anchored` now derived from parsed HIR
  for the mvs backend
- Differential test `tests/mvs_diff.rs` (mvs vs per_pattern, both reporting modes,
  anchored/width/case/no-literal rule sets) and first criterion throughput
  benchmark `benches/throughput.rs` (baseline in `RUNTIME.md`)

## [0.1.0] - 2026.12.08

### Added

- M1: workspace with root crate `minirehs` (public API assembly) and
  `crates/minirehs-per-pattern` (per_pattern backend)
- Core model: `Group` (build/match_any/find/matched_indexes/
  matched_patterns/count/scan/patterns/patterns_info/len/info), `Options`
  builder (case_insensitive/dot_all/multiline/existence_only/
  with_min_literal_len/with_backend), `Match`, `PatternInfo` (expression +
  effective flags + conservative `Anchor` classification), `GroupInfo`,
  `match_any` one-shot
- per_pattern backend: per-pattern `regex` crate matching (RE2 semantics),
  Go `FindAll*`-identical all-matches loop (including trailing empty matches),
  existence-only fast path (no offsets)
- Errors: `Error`/`Result` (thiserror) with pattern-indexed compile errors
- Tests: per_pattern backend unit tests, public API integration tests, and a
  12-case differential test against the Go upstream stdlib backend
  (`tests/gooracle.rs`, static expected data in `tests/gooracle_data.rs`)
- README rewritten for the project

## [2022.10.10] - 2022.10.10

### Fixes

- Fix Bug
