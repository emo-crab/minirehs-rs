//! `rehs-image` — the minirehs-rs compile-image toolchain (argh CLI).
//!
//! Builds a `.rehs` compile image from a JSON list of patterns
//! (`patterns.json`), verifies an existing image against the current
//! compiler (`--check`), or scans an input through a built image.
//!
//! ```sh
//! # generate rules.rehs from rules.json (an array of pattern strings)
//! rehs-image build --patterns rules.json --out rules.rehs
//!
//! # verify rules.rehs is in sync with rules.json under the current compiler
//! rehs-image build --patterns rules.json --out rules.rehs --check
//!
//! # scan an input through a built image
//! rehs-image scan --image rules.rehs --input sample.txt
//! ```
//!
//! This example is the Rust counterpart of the Go upstream
//! `tools/rehs-image` generator; the `embedded` example consumes the image it
//! produces at build time.

mod scan;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use argh::FromArgs;
use minirehs::{Backend, Group, Options};

/// The top-level image command: one subcommand.
#[derive(FromArgs)]
struct Cli {
  /// the subcommand to run.
  #[argh(subcommand)]
  command: Command,
}

/// The `rehs-image` subcommands.
#[derive(FromArgs)]
#[argh(subcommand)]
enum Command {
  /// build a `.rehs` image from a JSON patterns file.
  Build(BuildArgs),

  /// scan an input through a built image.
  Scan(scan::ScanArgs),
}

/// Build a `.rehs` image from a JSON patterns file.
#[derive(FromArgs)]
#[argh(subcommand, name = "build")]
/// Build a `.rehs` image from a JSON patterns file.
struct BuildArgs {
  /// the patterns file: a JSON array of pattern strings.
  #[argh(option)]
  patterns: PathBuf,

  /// the output `.rehs` image file (`--check` reads it instead of writing).
  #[argh(option, default = "PathBuf::from(\"rules.rehs\")")]
  out: PathBuf,

  /// the backend to compile with.
  #[argh(option, default = "String::from(\"mvs\")")]
  backend: String,

  /// verify an existing image against the current compiler (byte-for-byte)
  /// instead of writing one; a stale image is a non-zero exit.
  #[argh(switch)]
  check: bool,

  /// match case-insensitively.
  #[argh(switch)]
  case_insensitive: bool,

  /// let `.` match newlines.
  #[argh(switch)]
  dot_all: bool,

  /// let `^`/`$` match line boundaries.
  #[argh(switch)]
  multiline: bool,

  /// report existence only (no offsets).
  #[argh(switch)]
  existence_only: bool,

  /// the minimum required-literal length for the prefiltering backends.
  #[argh(option, default = "2")]
  min_literal_len: usize,
}

fn main() -> ExitCode {
  let cli: Cli = argh::from_env();
  match run(cli) {
    Ok(()) => ExitCode::SUCCESS,
    Err(message) => {
      eprintln!("rehs-image: {message}");
      ExitCode::FAILURE
    }
  }
}

fn run(cli: Cli) -> Result<(), String> {
  match cli.command {
    Command::Build(args) => build(args),
    Command::Scan(args) => scan::run(args),
  }
}

fn build(args: BuildArgs) -> Result<(), String> {
  let patterns = read_patterns(&args.patterns)?;
  let options = options_of(&args)?;
  let image = Group::build(&patterns, options)
    .map_err(|err| err.to_string())?
    .marshal_image()
    .map_err(|err| err.to_string())?;

  if args.check {
    let existing =
      fs::read(&args.out).map_err(|err| format!("read {}: {err}", args.out.display()))?;
    if existing == image {
      println!(
        "{} is up to date ({} patterns, {} bytes)",
        args.out.display(),
        patterns.len(),
        image.len()
      );
      return Ok(());
    }
    return Err(format!(
      "{} is stale: the current compiler produces {} bytes, the image holds {} bytes",
      args.out.display(),
      image.len(),
      existing.len()
    ));
  }

  fs::write(&args.out, &image).map_err(|err| format!("write {}: {err}", args.out.display()))?;
  println!(
    "wrote {} ({} patterns, {} bytes, backend {})",
    args.out.display(),
    patterns.len(),
    image.len(),
    args.backend
  );
  Ok(())
}

/// Reads a JSON array of pattern strings from `path`.
fn read_patterns(path: &std::path::Path) -> Result<Vec<String>, String> {
  let raw = fs::read(path).map_err(|err| format!("read {}: {err}", path.display()))?;
  let json: Vec<String> = serde_json::from_slice(&raw)
    .map_err(|err| format!("{}: not a JSON array of strings: {err}", path.display()))?;
  if json.is_empty() {
    return Err(format!(
      "{}: the pattern list must not be empty",
      path.display()
    ));
  }
  for (index, pattern) in json.iter().enumerate() {
    if pattern.is_empty() {
      return Err(format!("{}: pattern {index} is empty", path.display()));
    }
  }
  Ok(json)
}

/// Builds the group options from the build arguments.
fn options_of(args: &BuildArgs) -> Result<Options, String> {
  let backend = match args.backend.as_str() {
    "mvs" => Backend::Mvs,
    "engine" => Backend::Engine,
    "per_pattern" => Backend::PerPattern,
    other => {
      return Err(format!(
        "unknown backend '{other}' (expected mvs, engine or per_pattern)"
      ));
    }
  };
  Ok(
    Options::new()
      .with_backend(backend)
      .case_insensitive(args.case_insensitive)
      .dot_all(args.dot_all)
      .multiline(args.multiline)
      .existence_only(args.existence_only)
      .with_min_literal_len(args.min_literal_len),
  )
}
