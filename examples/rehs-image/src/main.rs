//! `rehs-image` — minirehs-rs 的编译镜像工具链（argh CLI）。
//!
//! 从 JSON 模式列表（`patterns.json`）构建 `.rehs` 编译镜像、
//! 用当前编译器校验已有镜像（`--check`），或用一个已构建镜像
//! 扫描输入。
//!
//! ```sh
//! # 从 rules.json（模式字符串数组）生成 rules.rehs
//! rehs-image build --patterns rules.json --out rules.rehs
//!
//! # 校验 rules.rehs 在当前编译器下与 rules.json 一致
//! rehs-image build --patterns rules.json --out rules.rehs --check
//!
//! # 通过已构建镜像扫描输入
//! rehs-image scan --image rules.rehs --input sample.txt
//! ```
//!
//! 本示例是 Go 上游 `tools/rehs-image` 生成器的 Rust 对应物；
//! `embedded` 示例在构建时消费它产出的镜像。

mod scan;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use argh::FromArgs;
use minirehs::{Backend, Group, Options};

/// 顶层 image 命令：一个子命令。
#[derive(FromArgs)]
struct Cli {
  /// 要执行的子命令。
  #[argh(subcommand)]
  command: Command,
}

/// `rehs-image` 的子命令。
#[derive(FromArgs)]
#[argh(subcommand)]
enum Command {
  /// 从 JSON 模式文件构建 `.rehs` 镜像。
  Build(BuildArgs),

  /// 通过已构建镜像扫描输入。
  Scan(scan::ScanArgs),
}

/// 从 JSON 模式文件构建 `.rehs` 镜像。
#[derive(FromArgs)]
#[argh(subcommand, name = "build")]
/// 从 JSON 模式文件构建 `.rehs` 镜像。
struct BuildArgs {
  /// 模式文件：模式字符串的 JSON 数组。
  #[argh(option)]
  patterns: PathBuf,

  /// 输出 `.rehs` 镜像文件（`--check` 时读它而不写入）。
  #[argh(option, default = "PathBuf::from(\"rules.rehs\")")]
  out: PathBuf,

  /// 用于编译的后端。
  #[argh(option, default = "String::from(\"mvs\")")]
  backend: String,

  /// 用当前编译器（逐字节）校验已有镜像而不是写入新镜像；
  /// 镜像过期时以非零码退出。
  #[argh(switch)]
  check: bool,

  /// 大小写不敏感匹配。
  #[argh(switch)]
  case_insensitive: bool,

  /// 开启 dot_all，让 `.` 匹配换行。
  #[argh(switch)]
  dot_all: bool,

  /// 开启 multiline，让 `^`/`$` 匹配行边界。
  #[argh(switch)]
  multiline: bool,

  /// 仅报告存在性（不报偏移）。
  #[argh(switch)]
  existence_only: bool,

  /// 预过滤后端的必需字面量最小长度。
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

/// 从 `path` 读取模式字符串的 JSON 数组。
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

/// 由 build 参数构造 group 选项。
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
