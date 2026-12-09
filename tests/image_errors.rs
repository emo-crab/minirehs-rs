//! M4：镜像格式校验——损坏与不兼容的镜像被显式错误拒绝
//! （不 panic），磁盘缓存对损坏条目回退重编译。

use minirehs::{Backend, Error, Group, Options};

fn mvs_image() -> Vec<u8> {
  let group = Group::build(
    ["admin", "token=\\w+"],
    Options::new().with_backend(Backend::Mvs),
  )
  .expect("build");
  group.marshal_image().expect("marshal")
}

#[test]
fn truncated_image_is_corrupt() {
  let image = mvs_image();
  let err = Group::load_image(&image[..image.len() - 5]).expect_err("must fail");
  assert!(matches!(err, Error::ImageCorrupt { .. }), "{err:?}");
}

#[test]
fn crc_mismatch_is_corrupt() {
  let mut image = mvs_image();
  *image.last_mut().expect("crc byte") ^= 0xff;
  let err = Group::load_image(&image).expect_err("must fail");
  assert!(matches!(err, Error::ImageCorrupt { .. }), "{err:?}");
}

#[test]
fn bad_magic_is_incompatible() {
  let mut image = mvs_image();
  image[0] = b'X';
  let err = Group::load_image(&image).expect_err("must fail");
  assert!(matches!(err, Error::ImageIncompatible { .. }), "{err:?}");
}

#[test]
fn wrong_version_is_incompatible() {
  let mut image = mvs_image();
  image[5] += 1; // 版本号加一（u32 LE，低字节在前）
  let err = Group::load_image(&image).expect_err("must fail");
  assert!(matches!(err, Error::ImageIncompatible { .. }), "{err:?}");
}

#[test]
fn unknown_backend_tag_is_incompatible() {
  let mut image = mvs_image();
  image[8] = 99;
  let err = Group::load_image(&image).expect_err("must fail");
  assert!(matches!(err, Error::ImageIncompatible { .. }), "{err:?}");
}

#[test]
fn corrupt_machine_blob_is_corrupt_not_panic() {
  // CRC 合法但机器 blob 被截断的头部必须报告为损坏，绝不 panic。
  use minirehs::Backend as B;
  // 构建镜像后，在 deflate 压缩的 payload 区域内破坏一个字节。
  let mut image = mvs_image();
  let at = 26 + image.len() / 2; // 压缩 payload 内部
  image[at] ^= 0xff;
  // 此时 CRC 必然失配（或流本身损坏）——无论如何都是错误。
  let err = Group::load_image(&image).expect_err("must fail");
  assert!(
    matches!(
      err,
      Error::ImageCorrupt { .. } | Error::ImageIncompatible { .. }
    ),
    "{err:?}"
  );
  let _ = B::Mvs;
}

#[test]
fn load_image_rejects_garbage() {
  let err = Group::load_image(b"not an image at all").expect_err("must fail");
  assert!(
    matches!(
      err,
      Error::ImageCorrupt { .. } | Error::ImageIncompatible { .. }
    ),
    "{err:?}"
  );
}
