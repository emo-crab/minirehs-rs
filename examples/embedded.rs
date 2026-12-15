//! `embedded` — 编译期内嵌 `.rehs` 镜像。
//!
//! `rules.rehs` 由 `rehs-image` CLI 从 `examples/embedded-patterns.json`
//! 生成（见 `IMAGE_FORMAT.md` / README），并通过 `include_bytes!` 内嵌进
//! 本二进制。启动时用 [`Group::load_image`] 加载镜像——不解析、不编译
//! 任何正则——再用内置的小 payload 扫一遍。
//!
//! 改动模式后需重新生成镜像（镜像已提交，过期镜像会直接变成
//! 构建/启动错误，而不是静默的规则变更）：
//!
//! ```sh
//! cargo run --example rehs-image -- build \
//!   --patterns examples/embedded-patterns.json --out examples/rules.rehs
//! cargo run --example rehs-image -- build \
//!   --patterns examples/embedded-patterns.json --out examples/rules.rehs --check
//! ```

use minirehs::Group;

/// 内嵌的编译镜像（由 `embedded-patterns.json` 生成）。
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
