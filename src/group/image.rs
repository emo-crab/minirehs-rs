//! group 的 `.rehs` 镜像 API：编译状态导出（`marshal_image`）与加载
//! （`load_image` / `load_or_compile`），含镜像 identity 校验与磁盘缓存。
use crate::options::Options;
use crate::pattern_info::PatternInfo;

use super::Group;

impl Group {
  /// 把本 group 的编译状态导出为 `.rehs` 镜像。
  ///
  /// 镜像携带后端的机器态（`mvs` 为每条模式的 NFA、必需字面量与锚定；
  /// `engine` 为字面量与窗口）以及逐字保留的表达式。per_pattern 后端
  /// 没有可导出的机器态，失败于 [`Error::ImageUnsupported`](crate::Error)。
  pub fn marshal_image(&self) -> crate::Result<Vec<u8>> {
    let options = self.options();
    let machines = self
      .plan()
      .machines()
      .ok_or_else(|| crate::Error::ImageUnsupported {
        backend: options.backend().to_string(),
      })?;
    let header = crate::image::format::Header {
      backend: options.backend(),
      flags: crate::image::format::flags_of(options),
      min_literal_len: options.min_literal_len() as u32,
      n_patterns: self.len() as u32,
      identity: crate::image::format::identity_of(self.patterns(), options),
    };
    crate::image::encode(&header, &machines, self.patterns())
  }

  /// 把 `.rehs` 镜像加载为 group，跳过纯 Rust 分析。
  ///
  /// 损坏或不兼容的镜像是显式 [`Error`](crate::Error)（`ImageCorrupt` /
  /// `ImageIncompatible`），绝不 panic。共享 regex 匹配器在加载时重建。
  pub fn load_image(data: &[u8]) -> crate::Result<Self> {
    let (header, patterns, machines) = crate::image::decode(data)?;
    let options = header.options();
    if patterns.is_empty() {
      return Err(crate::Error::EmptyPatterns);
    }
    // 记录的 identity 必须与解码出的表达式和选项一致；否则机器 blob
    // 与本次输入不对应。
    if crate::image::format::identity_of(&patterns, &options) != header.identity {
      return Err(crate::Error::ImageCorrupt {
        reason: "identity mismatch: image does not correspond to its expressions and options"
          .to_owned(),
      });
    }
    let (plan, always_on, anchors) = crate::backends::load_plan(&patterns, &options, &machines)?;
    let pattern_infos = patterns
      .iter()
      .zip(anchors.iter())
      .map(|(expression, anchored)| PatternInfo {
        expression: expression.clone(),
        case_insensitive: options.case_insensitive_enabled(),
        dot_all: options.dot_all_enabled(),
        multiline: options.multiline_enabled(),
        anchored: *anchored,
      })
      .collect();
    Ok(Self::from_parts(
      patterns,
      options,
      always_on,
      pattern_infos,
      plan,
    ))
  }

  /// 从磁盘缓存加载 group；未命中时编译并写入缓存。
  ///
  /// 缓存文件以编译 identity 为键：任何表达式、模式顺序或任何生效选项
  /// 变化都会未命中。损坏或不兼容的缓存文件回退为重新编译（并替换该
  /// 文件）；返回的 group 与全新构建完全一致。文件布局与原子性保证见
  /// `IMAGE_FORMAT.md`。
  pub fn load_or_compile(
    cache_dir: &std::path::Path,
    patterns: impl IntoIterator<Item = impl AsRef<str>>,
    options: Options,
  ) -> crate::Result<Self> {
    let patterns: Vec<String> = patterns
      .into_iter()
      .map(|p| p.as_ref().to_owned())
      .collect();
    let identity = crate::image::format::identity_of(&patterns, &options);
    if let Some(bytes) = crate::image::cache::read(cache_dir, identity)? {
      // 存在但无法加载的缓存条目已被 `cache::read` 删除；
      // 落到重新编译。
      if let Ok(group) = Self::load_image(&bytes) {
        return Ok(group);
      }
    }
    let group = Self::build(patterns.clone(), options.clone())?;
    let image = group.marshal_image()?;
    crate::image::cache::write(cache_dir, identity, &image)?;
    Ok(group)
  }
}
