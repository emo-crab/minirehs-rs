//! `rehs-image scan` 子命令：加载已构建镜像并扫描输入，打印命中。

use std::fs;
use std::path::PathBuf;

use argh::FromArgs;
use minirehs::Group;

/// 通过已构建镜像扫描一个输入。
#[derive(FromArgs)]
#[argh(subcommand, name = "scan")]
pub struct ScanArgs {
  /// 要加载的 .rehs 镜像文件。
  #[argh(option)]
  image: PathBuf,

  /// 待扫描的输入文件（省略 `--input` 时默认读 stdin）。
  #[argh(option)]
  input: Option<PathBuf>,

  /// 只打印命中的模式序号（每行一个）。
  #[argh(switch)]
  matched: bool,

  /// 首次命中即停（存在性检查；打印 `hit` 或 `no-hit`）。
  #[argh(switch)]
  any: bool,
}

/// 执行 scan 子命令。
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
