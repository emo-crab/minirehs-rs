//! `embedded` — compile-time embedding of a `.rehs` image.
//!
//! `rules.rehs` is generated from `examples/embedded-patterns.json` by the
//! `rehs-image` CLI (see `IMAGE_FORMAT.md` / the README) and embedded into
//! this binary with `include_bytes!`. At startup the image is loaded with
//! [`Group::load_image`] — no regex is parsed or compiled — and a small
//! built-in payload is scanned through it.
//!
//! Regenerate the image after changing the patterns (it is committed, so a
//! stale image is a build/startup error, not a silent rule change):
//!
//! ```sh
//! cargo run --example rehs-image -- build \
//!   --patterns examples/embedded-patterns.json --out examples/rules.rehs
//! cargo run --example rehs-image -- build \
//!   --patterns examples/embedded-patterns.json --out examples/rules.rehs --check
//! ```

use minirehs::Group;

/// The embedded compile image (generated from `embedded-patterns.json`).
static IMAGE: &[u8] = include_bytes!("rules.rehs");

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let group = Group::load_image(IMAGE)?;
  let data = "user admin token=abc123 AKIA0123456789ABCDEF Password=hunter2 admin end";
  println!("embedded image: {} patterns", group.len());
  for match_ in group.find(data) {
    println!(
      "pattern[{}] {:?} at {:?}: {:?}",
      match_.pattern,
      match_.pattern_str(&group),
      match_.from,
      match_.value(data)
    );
  }
  println!("any hit: {}", group.match_any(data));
  Ok(())
}
