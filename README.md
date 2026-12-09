<!-- Improved compatibility of back to top link: See: https://github.com/emo-rust/minirehs-rs/pull/73 -->
<a name="readme-top"></a>

<!-- PROJECT SHIELDS -->

[![Contributors][contributors-shield]][contributors-url]
[![Forks][forks-shield]][forks-url]
[![Stargazers][stars-shield]][stars-url]
[![Issues][issues-shield]][issues-url]
[![MIT License][license-shield]][license-url]
[![LinkedIn][linkedin-shield]][linkedin-url]

<!-- PROJECT LOGO -->
<br />
<div align="center">
  <a href="https://github.com/emo-rust/minirehs-rs">
    <img src="images/logo.png" alt="Logo" width="80" height="80" />
  </a>

  <h3 align="center">minirehs-rs</h3>

  <p align="center">
    A pure-Rust rewrite of minirehs (mini Regex Hyperscan) — a multi-regex batch matching engine with a compile-then-scan model.
    <br />
    <a href="#roadmap"><strong>Explore the docs »</strong></a>
    <br />
    <br />
    <a href="https://github.com/emo-rust/minirehs-rs/issues">Report Bug</a>
    ·
    <a href="https://github.com/emo-rust/minirehs-rs/issues">Request Feature</a>
  </p>
</div>

## About The Project

minirehs-rs rewrites [minirehs](https://github.com/yaklang/minirehs) (a Go + C99 SIMD multi-regex engine) in pure Rust,
following the Hyperscan-style "compile then scan" model:

- compile hundreds or thousands of regular expressions once into an immutable
  group (a database);
- scan one input once and report which patterns hit;
- avoid the O(N_patterns x N_bytes) cost of matching every pattern over the
  whole input.

The rewrite is a clean-room port: no cgo, no linked C libraries, no vendored
C SIMD kernels. Matching semantics follow RE2 (leftmost, no backtracking).

### Backends

| Backend  | Status    | `.rehs` image | Strategy                                                        |
| -------- | --------- | ------------- | --------------------------------------------------------------- |
| `mvs`    | shipped   | yes           | Glushkov bit-parallel NFA + Aho-Corasick literal prefilter (default) |
| `engine` | shipped   | yes           | Teddy-style bit-parallel multi-literal prefilter + neighborhood-window verification (+ scalar Aho-Corasick reference path) |
| `stdlib` | shipped   | no            | per-pattern `regex` crate matching; correctness oracle and baseline |

All backends must produce byte-identical hit sets for the same pattern set and
input; the stdlib backend is the internal oracle in differential tests, and a
Go-upstream differential baseline pins the expected outputs
(`tests/gooracle.rs`).

## Usage

```rust
use minirehs::{Group, Options};

// Compile once...
let group = Group::build(
  ["admin", "token=\\w+", "(?i)password"],
  Options::new(),
)?;

// ...scan many inputs.
let data = "user admin token=abc123 sees Password=xyz";
assert!(group.match_any(data));          // existence, stops at first hit
for m in group.find(data) {              // every hit with byte offsets
  println!("{} at {:?}: {:?}", m.pattern_str(&group), m.from, m.value(data));
}
group.matched_indexes(data);             // deduplicated pattern indices
group.matched_patterns(data);            // deduplicated pattern expressions
group.count(data);                       // total hits
group.scan(data, |m| { /* stream, return false to stop */ true });

// One-shot check without keeping a group.
minirehs::match_any(["\\bfoo\\b", "bar"], "a foo b")?;
```

Options (builder style, all optional, Go-upstream defaults):

- `case_insensitive(bool)` — equivalent to prefixing every pattern with `(?i)`
- `dot_all(bool)` — `.` matches newlines, like `(?s)`
- `multiline(bool)` — `^`/`$` match line boundaries, like `(?m)`
- `existence_only(bool)` — report which patterns hit without offsets
  (`from`/`to` are `None`; the Go upstream reports `From`/`To` as `-1`)
- `with_min_literal_len(usize)` — prefilter literal-length threshold
- `with_backend(Backend)` — select a backend. `mvs` is the default
  (Glushkov bit-parallel NFA + literal prefilter); `engine` is the Teddy-style
  bit-parallel multi-literal prefilter with neighborhood-window verification;
  `stdlib` is the per-pattern oracle/baseline

Hit offsets are byte offsets into the input, half-open `[from, to)`, exactly
like the Go upstream.

`Group::patterns_info()` / `Group::pattern_info(i)` expose per-pattern
compile-time metadata (`PatternInfo`): the expression, the effective flag
attributes, and a top-level anchoring classification (`Anchor`) — derived from
the parsed HIR by the mvs backend, approximated from the expression by the
stdlib backend.

### Semantic note (unicode classes)

The Go upstream stdlib backend verifies with `regexp.FindAllIndex([]byte)`,
whose `\w`/`\d`/`\s`/`\b` are **ASCII** classes while `.` and negated classes
are **rune-aware** (byte offsets). The Rust `regex` string engine matches the
Go oracle byte-for-byte on pure-ASCII input and for `.`/ranges/literals/
case-folding; it diverges from Go **only** in the *Unicode vs ASCII
membership* of `\w`/`\d`/`\s`/`\b` on non-ASCII text (e.g. `\w+` over
`"café"` yields `café` here but `caf` in Go). No single Rust engine mode
reproduces Go's exact hybrid; this is a known, pinned divergence
(`tests/tests.rs::document_unicode_class_divergence`) and does not affect the
M1 differential corpus (ASCII). Byte-level backends (M2/M3) must decide their
class semantics before byte-exact unicode parity.

## Compile images, disk cache and CLI toolchain (M4)

A compiled group can be exported to a portable `.rehs` image and re-loaded
without re-running the pure-Rust compile analysis (Glushkov NFA, literal and
window extraction). The image is a versioned, CRC-checked, deflate-compressed
container (`flate2` pure-Rust miniz backend + `crc32fast`); the byte layout is
documented in [`IMAGE_FORMAT.md`](IMAGE_FORMAT.md).

```rust
// Export the compiled machine state (mvs / engine; stdlib has no image).
let image: Vec<u8> = group.marshal_image()?;

// Re-load it later — the hit set is identical to a fresh build.
let group = Group::load_image(&image)?;

// Disk cache: keyed by a compile-identity hash; a miss compiles and writes
// atomically, a corrupt entry falls back to recompiling and is replaced.
let group = Group::load_or_compile(
  std::path::Path::new(".cache"),
  ["admin", "token=\\w+"],
  Options::new(),
)?;
```

Validation is explicit, never a panic: bad magic / unknown backend tag /
unsupported version → `Error::ImageIncompatible`; bad CRC / lengths /
machine blob → `Error::ImageCorrupt`; cache I/O → `Error::ImageIo`. Images
of a different backend or version are refused, so a format change is always
an explicit rejection of the old image.

The CLI toolchain (`examples/rehs-image`, argh-based) builds images from a
JSON rules file and verifies them against the current compiler:

```sh
cargo run --example rehs-image -- build \
  --patterns rules.json --out rules.rehs [--backend mvs|engine] \
  [--case-insensitive] [--dot-all] [--multiline] [--existence-only] [--min-literal-len N]
cargo run --example rehs-image -- build --patterns rules.json --out rules.rehs --check
cargo run --example rehs-image -- scan --image rules.rehs [--input file | stdin] [--matched | --any]
```

`examples/embedded` shows compile-time embedding: a generated
`examples/rules.rehs` (from `examples/embedded-patterns.json`) is pulled in
with `include_bytes!` and scanned via `Group::load_image` at startup.
Regenerate the image after changing the patterns (`--check` catches a stale
one).

The shared `regex` matcher is **not** serialized in the image (the pure-Rust
crate exposes no stable search-automaton serialization); it is rebuilt on
load from the stored expressions. Compile/load numbers and why the speedup
is bounded by that cost floor are in [`RUNTIME_PERFORMANCE.md`](RUNTIME_PERFORMANCE.md).

## Performance

- Scan throughput (M1 rule set, ~358 KB, all three backends) and the
  engine backend's relative speedup on multi-literal / wide-bounded-context
  payloads: `RUNTIME.md`, reproducible via
  `cargo bench --bench throughput --profile test`.
- Image compile/load/cache timing and image sizes: `RUNTIME_PERFORMANCE.md`,
  reproducible via `cargo bench --bench compile_store --profile test`.

## Getting Started

```sh
cargo build --workspace
cargo test --workspace      # unit + differential + image round-trip/cache tests
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check
cargo run --example example
cargo bench --bench throughput --profile test       # scan throughput
cargo bench --bench compile_store --profile test    # image compile/load/cache
```

### Development layout

```text
src/                        public API: Group, Options, Match, errors, image
src/image/                  .rehs image: format (header/compress/crc) + disk cache
crates/minirehs-stdlib/     stdlib backend (regex crate, per-pattern)
crates/minirehs-mvs/        mvs backend (Glushkov bit-parallel NFA + literal prefilter)
crates/minirehs-engine/     engine backend (Teddy prefilter + neighborhood windows)
tests/image_roundtrip.rs    MarshalImage→LoadImage byte-identical round-trips
tests/image_cache.rs        disk cache: hit / corrupt fallback / identity miss
tests/image_errors.rs       corrupt & incompatible image rejection
examples/rehs-image/        argh CLI: build/check/scan .rehs images
examples/embedded.rs        compile-time-embedded image (include_bytes!)
benches/compile_store.rs    image compile/load/cache timing + sizes
tests/gooracle.rs           Go-upstream differential test (static expected data)
tests/gooracle_data.rs      expected hit sets from the Go upstream stdlib backend
```

### Differential testing

`tests/gooracle.rs` pins 12 rule sets (case folding, anchors, alternation,
repetition, empty matches, unicode, existence semantics) against outputs
produced by the Go upstream stdlib backend; regeneration of the expected data
requires a Go toolchain and the upstream checkout and is not part of
`cargo test`.

## Roadmap

- [x] M1 — skeleton, core model, stdlib oracle backend, Go differential baseline
- [x] M2 — `mvs` backend (Glushkov bit-parallel NFA, literal prefilter, exact offsets, default)
- [x] M3 — `engine` backend (Teddy-style bit-parallel prefilter, neighborhood-window verification, scalar Aho-Corasick reference path)
- [x] M4 — `.rehs` image format, disk cache, CLI toolchain, benchmarks and performance docs

## Contributing

Contributions are what make the open-source community such an amazing place to learn, inspire, and create. Any contributions you make are **greatly appreciated**.

1. Fork the Project
2. Create your Feature Branch (`git checkout -b feature/AmazingFeature`)
3. Commit your Changes (`git commit -m 'feat: add AmazingFeature'`)
4. Push to the Branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

## License

Distributed under the MIT License. See `LICENSE` for more information.

## Contact

Project Link: [https://github.com/emo-rust/minirehs-rs](https://github.com/emo-rust/minirehs-rs)

## Acknowledgments

- [minirehs](https://github.com/yaklang/minirehs) — the Go implementation whose
  API semantics and compile-then-scan model this project targets
- [Hyperscan](https://github.com/intel/hyperscan) — the compile-then-scan model
- [regex](https://crates.io/crates/regex) — the RE2-compatible matching engine

<p align="right">
  <a href="#readme-top">Back to top</a>
</p>

<!-- MARKDOWN LINKS & IMAGES -->

[contributors-shield]: https://img.shields.io/github/contributors/emo-rust/minirehs-rs.svg?style=for-the-badge
[contributors-url]: https://github.com/emo-rust/minirehs-rs/graphs/contributors
[forks-shield]: https://img.shields.io/github/forks/emo-rust/minirehs-rs.svg?style=for-the-badge
[forks-url]: https://github.com/emo-rust/minirehs-rs/network/members
[stars-shield]: https://img.shields.io/github/stars/emo-rust/minirehs-rs.svg?style=for-the-badge
[stars-url]: https://github.com/emo-rust/minirehs-rs/stargazers
[issues-shield]: https://img.shields.io/github/issues/emo-rust/minirehs-rs.svg?style=for-the-badge
[issues-url]: https://github.com/emo-rust/minirehs-rs/issues
[license-shield]: https://img.shields.io/github/license/emo-rust/minirehs-rs.svg?style=for-the-badge
[license-url]: https://github.com/emo-rust/minirehs-rs/blob/main/LICENSE
[linkedin-shield]: https://img.shields.io/badge/-LinkedIn-black.svg?style=for-the-badge&logo=linkedin&colorB=555
[linkedin-url]: https://www.linkedin.com/in/kali-team
