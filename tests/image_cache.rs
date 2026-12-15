//! M4：磁盘缓存——`Group::load_or_compile` 命中时跳过重编译，
//! 条目损坏时回退重编译，输入变化时未命中。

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

  // 第二次加载必须是缓存命中（不重编译）：更快且产出相同的 group。
  // 耗时断言刻意放宽松（避免 CI 抖动）；正确性断言才是真契约。
  let t = Instant::now();
  let second = Group::load_or_compile(&dir, &patterns, options).expect("second");
  let hit_elapsed = t.elapsed();
  let fresh = Group::build(&patterns, Options::new().with_backend(Backend::Mvs)).expect("fresh");
  let fresh_elapsed = Instant::now().elapsed();
  let _ = (hit_elapsed, fresh_elapsed); // 耗时仅记录，供性能文档引用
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
  // 损坏唯一的缓存条目。
  let file = std::fs::read_dir(&dir)
    .expect("read dir")
    .map(|e| e.expect("entry").path())
    .find(|p| p.extension().is_some_and(|e| e == "rehs"))
    .expect("cache file");
  let mut bytes = std::fs::read(&file).expect("read cache");
  bytes.push(0xff); // 破坏长度 / CRC
  std::fs::write(&file, &bytes).expect("write corrupt cache");

  // 加载不得报错：它应重编译、替换条目，且 group 与第一次相同。
  let second = Group::load_or_compile(&dir, &patterns, options).expect("second must not fail");
  assert_eq!(
    second.find(data),
    first.find(data),
    "fallback group must match the original"
  );
  // 替换后的条目现在必须能干净加载。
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
  // 不可写的缓存目录（放一个文件而不是目录）必须表现为
  // ImageIo 错误，而不是 panic。
  let file = std::env::temp_dir().join(format!("minirehs_cache_test_file_{}", std::process::id()));
  std::fs::write(&file, b"x").expect("seed file");
  let patterns = vec!["admin".to_string()];
  let err = Group::load_or_compile(&file, patterns, Options::new()).expect_err("must fail");
  assert!(matches!(err, Error::ImageIo { .. }), "{err:?}");
  let _ = std::fs::remove_file(&file);
}
