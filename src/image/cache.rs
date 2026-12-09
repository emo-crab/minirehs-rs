//! The on-disk image cache.
//!
//! One group maps to one file in a directory: the file name is the compile
//! identity's 16-hex-digit FNV-1a hash, so a change to any expression, the
//! pattern order, or any effective option misses the cache and recompiles.
//! Writes are atomic (a sibling temp file, fsync, then rename over the cache
//! file), so a crashed write never leaves a half-written cache entry; readers
//! only ever see a complete file. A corrupt or incompatible cache file is a
//! fallback, not an error: the caller recompiles and replaces it.

use std::fs;
use std::io::Write;
use std::path::Path;

use crate::errors::{Error, Result};

/// The file name of the cache file for an identity (16 hex digits + `.rehs`).
pub(crate) fn cache_file_name(identity: u64) -> String {
  format!("{identity:016x}.rehs")
}

/// Reads the cache file for `dir` + `identity`, or `None` when it is absent.
///
/// A present-but-corrupt or incompatible file is *removed* (it is stale or
/// damaged, and the caller will recompile and rewrite it) and reported as
/// `None`; only a genuine read I/O failure is an error.
pub(crate) fn read(dir: &Path, identity: u64) -> Result<Option<Vec<u8>>> {
  let path = dir.join(cache_file_name(identity));
  match fs::read(&path) {
    Ok(bytes) => {
      // Pre-validate before handing the bytes to the caller: a corrupt cache
      // is not an I/O failure, so remove it and fall back to a miss.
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

/// Atomically writes `image` to the cache file for `dir` + `identity`.
///
/// The write goes to a sibling temp file which is fsynced and then renamed
/// over the target; the target directory is created on demand.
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
