//! 磁盘镜像缓存。
//!
//! 一个 group 对应一个目录中的一个文件：文件名是编译 identity 的
//! 16 位十六进制 FNV-1a 哈希，因此任何表达式、模式顺序或生效选项
//! 变化都会未命中并重新编译。写入是原子的（兄弟临时文件、fsync、再
//! rename 覆盖缓存文件），崩溃的写入绝不会留下半写条目；读取方只能
//! 看到完整文件。损坏或不兼容的缓存文件是回退而非错误：调用方重新
//! 编译并替换它。

use std::fs;
use std::io::Write;
use std::path::Path;

use crate::errors::{Error, Result};

/// 某 identity 缓存文件的文件名（16 位十六进制 + `.rehs`）。
pub(crate) fn cache_file_name(identity: u64) -> String {
  format!("{identity:016x}.rehs")
}

/// 读取 `dir` + `identity` 的缓存文件；不存在时返回 `None`。
///
/// 存在但损坏或不兼容的文件会被*删除*（它已过期或已损坏，调用方会
/// 重新编译并重写），并以 `None` 上报；只有真正的读取 I/O 失败才是
/// 错误。
pub(crate) fn read(dir: &Path, identity: u64) -> Result<Option<Vec<u8>>> {
  let path = dir.join(cache_file_name(identity));
  match fs::read(&path) {
    Ok(bytes) => {
      // 把字节交给调用方之前先预校验：损坏的缓存不是 I/O 失败，
      // 删除它并回退为未命中。
      if !crate::image::cheap_valid(&bytes) {
        tracing::warn!("removing corrupt image cache entry at {}", path.display());
        let _ = fs::remove_file(&path);
        Ok(None)
      } else {
        Ok(Some(bytes))
      }
    }
    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
    Err(err) => Err(Error::ImageIo {
      reason: format!("read {}: {err}", path.display()),
    }),
  }
}

/// 原子地把 `image` 写入 `dir` + `identity` 的缓存文件。
///
/// 写入先落到兄弟临时文件，fsync 后 rename 覆盖目标；目标目录按需
/// 创建。
pub(crate) fn write(dir: &Path, identity: u64, image: &[u8]) -> Result<()> {
  fs::create_dir_all(dir).map_err(|err| Error::ImageIo {
    reason: format!("create cache directory {}: {err}", dir.display()),
  })?;
  let target = dir.join(cache_file_name(identity));
  let temp = dir.join(format!(".{}.tmp", cache_file_name(identity)));
  let result = (|| -> std::result::Result<(), Error> {
    let mut file = fs::File::create(&temp).map_err(|err| Error::ImageIo {
      reason: format!("create temp cache file {}: {err}", temp.display()),
    })?;
    file
      .write_all(image)
      .and_then(|_| file.sync_all())
      .map_err(|err| Error::ImageIo {
        reason: format!("write cache file {}: {err}", temp.display()),
      })?;
    fs::rename(&temp, &target).map_err(|err| Error::ImageIo {
      reason: format!("replace cache file {}: {err}", target.display()),
    })
  })();
  if result.is_err() {
    let _ = fs::remove_file(&temp);
  }
  result
}
