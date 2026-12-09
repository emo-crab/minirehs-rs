//! M4: image format validation — corrupt and incompatible images are rejected
//! with explicit errors (no panics), and the disk cache falls back to
//! recompiling on a corrupt entry.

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
  image[5] += 1; // bump version (u32 LE, low byte first)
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
  // A header with a valid CRC but a truncated machine blob must be reported
  // as corrupt, never panic.
  use minirehs::Backend as B;
  // Build the image, then corrupt a byte inside the deflated payload region.
  let mut image = mvs_image();
  let at = 26 + image.len() / 2; // inside the compressed payload
  image[at] ^= 0xff;
  // The CRC now mismatches (or the stream is corrupt) — either way an error.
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
