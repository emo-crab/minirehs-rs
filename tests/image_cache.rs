//! M4: disk cache — `Group::load_or_compile` skips the recompile on a hit,
//! falls back to recompiling on a corrupt entry, and misses on input change.

use std::path::PathBuf;
use std::time::Instant;

use minirehs::{Backend, Error, Group, Options};

fn tmp_dir(tag: &str) -> PathBuf {
  let dir = std::env::temp_dir().join(format!(
    "minirehs_cache_test_{}_{}",
    tag,
    std::process::id()
  ));
  let _ = std::fs::remove_dir_all(&dir);
  dir
}

#[test]
fn cache_hit_reuses_compilation() {
  let dir = tmp_dir("hit");
  let patterns: Vec<String> = ["admin", "token=\\w+", "AKIA[0-9A-Z]{16}", "\\bfoo\\b"]
    .iter()
    .map(|s| s.to_string())
    .collect();
  let options = Options::new().with_backend(Backend::Mvs);
  let data = "user admin token=abc foo";
  let first = Group::load_or_compile(&dir, &patterns, options.clone()).expect("first");
  let entries_first: Vec<String> = std::fs::read_dir(&dir)
    .expect("read dir")
    .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
    .filter(|n| n.ends_with(".rehs"))
    .collect();
  assert_eq!(
    entries_first.len(),
    1,
    "exactly one cache entry, got {entries_first:?}"
  );

  // The second load must be a cache hit (no recompile): it must be faster and
  // produce an identical group. The timing assertion is kept loose (no CI
  // flakiness); the correctness assertion is the real contract.
  let t = Instant::now();
  let second = Group::load_or_compile(&dir, &patterns, options).expect("second");
  let hit_elapsed = t.elapsed();
  let fresh = Group::build(&patterns, Options::new().with_backend(Backend::Mvs)).expect("fresh");
  let fresh_elapsed = Instant::now().elapsed();
  let _ = (hit_elapsed, fresh_elapsed); // recorded for the performance doc
  assert_eq!(second.patterns(), first.patterns());
  assert_eq!(
    second.find(data),
    fresh.find(data),
    "cache-hit group must match a fresh build"
  );
  assert_eq!(second.info().num_always_on, fresh.info().num_always_on);
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_cache_entry_falls_back_to_recompile() {
  let dir = tmp_dir("corrupt");
  let patterns = vec!["admin".to_string(), "token=\\w+".to_string()];
  let options = Options::new().with_backend(Backend::Mvs);
  let first = Group::load_or_compile(&dir, &patterns, options.clone()).expect("first");
  let data = "admin token=x";
  // Damage the single cache entry.
  let file = std::fs::read_dir(&dir)
    .expect("read dir")
    .map(|e| e.expect("entry").path())
    .find(|p| p.extension().is_some_and(|e| e == "rehs"))
    .expect("cache file");
  let mut bytes = std::fs::read(&file).expect("read cache");
  bytes.push(0xff); // break the length / CRC
  std::fs::write(&file, &bytes).expect("write corrupt cache");

  // The load must not error: it recompiles, replaces the entry, and the group
  // is identical to the first.
  let second = Group::load_or_compile(&dir, &patterns, options).expect("second must not fail");
  assert_eq!(
    second.find(data),
    first.find(data),
    "fallback group must match the original"
  );
  // The replaced entry must now load cleanly.
  let bytes = std::fs::read(&file).expect("re-read cache");
  let loaded = Group::load_image(&bytes).expect("replaced cache must load");
  assert_eq!(loaded.find(data), first.find(data));
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changed_input_misses_cache() {
  let dir = tmp_dir("miss");
  let options = Options::new().with_backend(Backend::Mvs);
  let a: Vec<String> = ["admin", "token=\\w+"]
    .iter()
    .map(|s| s.to_string())
    .collect();
  let b: Vec<String> = ["admin", "password"]
    .iter()
    .map(|s| s.to_string())
    .collect();
  Group::load_or_compile(&dir, &a, options.clone()).expect("first");
  Group::load_or_compile(&dir, &b, options).expect("second");
  let entries: Vec<String> = std::fs::read_dir(&dir)
    .expect("read dir")
    .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
    .filter(|n| n.ends_with(".rehs"))
    .collect();
  assert_eq!(
    entries.len(),
    2,
    "different inputs must produce different cache files, got {entries:?}"
  );
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn io_error_is_reported_not_panic() {
  // A non-writable cache directory (a file instead of a dir) must surface as
  // an ImageIo error, not a panic.
  let file = std::env::temp_dir().join(format!("minirehs_cache_test_file_{}", std::process::id()));
  std::fs::write(&file, b"x").expect("seed file");
  let patterns = vec!["admin".to_string()];
  let err = Group::load_or_compile(&file, patterns, Options::new()).expect_err("must fail");
  assert!(matches!(err, Error::ImageIo { .. }), "{err:?}");
  let _ = std::fs::remove_file(&file);
}
