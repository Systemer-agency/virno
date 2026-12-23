//! The crate's test pack (`testdata/ua-classifiers-test.oblikdata`): real codes, a small subset of
//! every set (the codes the tests name), signed with the test key. Next to it are its rows
//! (`testdata/sets/*.jsonl`, for a readable diff) and the manifest without the hashes
//! (`testdata/manifest.json`). This test keeps the pack equal to them;
//! `PACK_UPDATE=1 cargo test -p engine --lib reference::testpack` writes it anew.

use super::TrustedKeys;
use super::keys::test_signing_key;
use super::manifest::PackManifest;
use super::pack::{PackFile, Unsigned, parse_rows, write_pack};
use super::store::TEST_PACK;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata");

/// Builds the pack from the rows and the manifest in `testdata/`.
fn packed() -> Vec<u8> {
    let manifest: PackManifest =
        serde_json::from_str(&std::fs::read_to_string(format!("{DIR}/manifest.json")).unwrap())
            .unwrap();
    let sets: Vec<(String, Vec<super::SetRow>)> = manifest
        .sets
        .iter()
        .map(|s| {
            let bytes = std::fs::read(format!("{DIR}/sets/{}.jsonl", s.code)).unwrap();
            (s.code.clone(), parse_rows(&s.code, &bytes).unwrap())
        })
        .collect();
    write_pack(manifest, &sets, Some(&test_signing_key())).unwrap()
}

#[test]
fn the_test_pack_is_its_rows() {
    let want = packed();
    if std::env::var_os("PACK_UPDATE").is_some() {
        std::fs::write(format!("{DIR}/ua-classifiers-test.oblikdata"), &want).unwrap();
        return;
    }
    assert!(
        TEST_PACK == want.as_slice(),
        "testdata/ua-classifiers-test.oblikdata differs from testdata/sets and manifest.json: \
         PACK_UPDATE=1 cargo test -p engine --lib reference::testpack"
    );
    let pack = PackFile::open(TEST_PACK, &TrustedKeys::with_test_key(), Unsigned::Refuse).unwrap();
    assert_eq!(pack.signed_by.as_deref(), Some(super::keys::TEST_KEY_ID));
    // The program does not trust the test key.
    assert!(PackFile::open(TEST_PACK, &TrustedKeys::official(), Unsigned::Refuse).is_err());
}
