// SPDX-License-Identifier: EUPL-1.2
use std::fs;

use hashtree_rs::algorithm::Algorithm;
use hashtree_rs::hashing::hash_file;
use hashtree_rs::model::DigestResult;

#[test]
fn digest_result_matches_on_common_algorithm() {
    let mut left = DigestResult::default();
    left.add_digest(Algorithm::Sha1, "aaaaaaaa");
    left.add_digest(Algorithm::Md5, "bbbbbbbb");

    let mut right = DigestResult::default();
    right.add_digest(Algorithm::Sha1, "aaaaaaaa");

    assert!(left.matches(&right));
    assert!(right.matches(&left));
}

#[test]
fn digest_result_without_common_algorithm_does_not_match() {
    let mut left = DigestResult::default();
    left.add_digest(Algorithm::Sha1, "aaaaaaaa");

    let mut right = DigestResult::default();
    right.add_digest(Algorithm::Md5, "aaaaaaaa");

    assert!(!left.matches(&right));
}

#[test]
fn hash_file_computes_known_md5_and_sha256() {
    let temp = tempfile::tempdir().expect("temp directory should be created");
    let file_path = temp.path().join("sample.txt");
    fs::write(&file_path, b"abc").expect("fixture file should be written");

    let digests = hash_file(&file_path, &[Algorithm::Md5, Algorithm::Sha256])
        .expect("hashing should succeed");

    assert_eq!(
        digests.digests.get(&Algorithm::Md5).map(String::as_str),
        Some("900150983cd24fb0d6963f7d28e17f72")
    );
    assert_eq!(
        digests.digests.get(&Algorithm::Sha256).map(String::as_str),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
}

#[test]
fn hash_file_computes_known_ripemd160() {
    let temp = tempfile::tempdir().expect("temp directory should be created");
    let file_path = temp.path().join("sample.txt");
    fs::write(&file_path, b"abc").expect("fixture file should be written");

    let digests = hash_file(&file_path, &[Algorithm::Ripemd160]).expect("hashing should succeed");

    assert_eq!(
        digests
            .digests
            .get(&Algorithm::Ripemd160)
            .map(String::as_str),
        Some("8eb208f7e05d987a9b044a8e98c6b087f15a0bfc")
    );
}
