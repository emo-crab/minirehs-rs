//! The `rehs-image scan` subcommand: load a built image and scan an input
//! through it, printing the hits.

use std::fs;
use std::path::PathBuf;

use argh::FromArgs;
use minirehs::Group;

/// Scan an input through a built image.
#[derive(FromArgs)]
#[argh(subcommand, name = "scan")]
pub struct ScanArgs {
  /// the `.rehs` image file.
  #[argh(option)]
  image: PathBuf,

  /// the input file to scan (defaults to stdin when `--input` is omitted).
  #[argh(option)]
  input: Option<PathBuf>,

  /// print only the pattern indices that hit (one per line).
  #[argh(switch)]
  matched: bool,

  /// stop at the first hit (existence check; prints `hit` or `no-hit`).
  #[argh(switch)]
  any: bool,
}

/// Runs the scan subcommand.
pub fn run(args: ScanArgs) -> Result<(), String> {
  let image =
    fs::read(&args.image).map_err(|err| format!("read {}: {err}", args.image.display()))?;
  let group = Group::load_image(&image).map_err(|err| format!("load image: {err}"))?;
  let data = match &args.input {
    Some(path) => {
      fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?
    }
    None => {
      let mut data = String::new();
      std::io::Read::read_to_string(&mut std::io::stdin(), &mut data)
        .map_err(|err| format!("read stdin: {err}"))?;
      data
    }
  };

  if args.any {
    println!(
      "{}",
      if group.match_any(&data) {
        "hit"
      } else {
        "no-hit"
      }
    );
    return Ok(());
  }

  if args.matched {
    for index in group.matched_indexes(&data) {
      println!("{index}");
    }
    return Ok(());
  }

  for match_ in group.find(&data) {
    println!(
      "pattern[{}] {:?} at {:?}: {:?}",
      match_.pattern,
      match_.pattern_str(&group),
      match_.from,
      match_.value(&data)
    );
  }
  Ok(())
}
