// SPDX-License-Identifier: EUPL-1.2
use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[test]
fn generate_json_manifest_contains_expected_shape() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes.json");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();

    assert!(output_manifest.exists(), "manifest should exist");

    let raw = fs::read_to_string(output_manifest).expect("manifest should be readable");
    let json: Value = serde_json::from_str(&raw).expect("manifest should be valid json");

    assert!(
        json.get("constructionInfo").is_some(),
        "constructionInfo must be present"
    );

    let content = json
        .get("content")
        .and_then(Value::as_object)
        .expect("content should be an object");

    assert_eq!(content.len(), 3, "fixture should hash exactly three files");

    for digest_array in content.values() {
        let digests = digest_array
            .as_array()
            .expect("digest entry should be an array");
        assert!(
            !digests.is_empty(),
            "every file should have at least one digest"
        );
        assert!(
            digests
                .iter()
                .filter_map(Value::as_str)
                .any(|digest| digest.starts_with("sha-256:")),
            "each file should include a sha-256 digest"
        );
    }
}

#[test]
fn verify_mode_passes_for_fresh_manifest() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes.json");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("verify")
        .arg("-i")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success()
        .stdout(predicate::str::contains("*** PASSED VERIFICATION ***"));
}

#[test]
fn verify_mode_reports_differences_when_file_changes() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes.json");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();

    fs::write(
        tree_dir.join("alpha.txt"),
        "This file changed after manifest generation\n",
    )
    .expect("should be able to modify fixture copy");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("verify")
        .arg("-i")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .code(1)
        .stdout(predicate::str::contains("There are differences."));
}

#[test]
fn old_style_roundtrip_verification_passes() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes-old.txt");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("-s")
        .arg("old")
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();

    let first_line = fs::read_to_string(&output_manifest)
        .expect("old-style output should be readable")
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        first_line.starts_with("Generated with: "),
        "old-style output should start with expected header"
    );

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("verify")
        .arg("-i")
        .arg(&output_manifest)
        .arg("-s")
        .arg("old")
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success()
        .stdout(predicate::str::contains("*** PASSED VERIFICATION ***"));
}

#[test]
fn output_file_requires_force_overwrite() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes.json");

    fs::write(&output_manifest, "already exists\n")
        .expect("should create pre-existing output file");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .code(7)
        .stderr(predicate::str::contains(
            "exists or not forced to be overwritten",
        ));

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--force")
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();
}

#[test]
fn create_supports_jobs_and_compact_json() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes-compact.json");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--sha-256")
        .arg("--jobs")
        .arg("2")
        .arg("--compact-json")
        .arg(&tree_dir)
        .assert()
        .success();

    let raw = fs::read_to_string(&output_manifest).expect("manifest should be readable");
    assert!(
        !raw.contains("\n  \"constructionInfo\""),
        "compact json should not be pretty-printed"
    );

    let json: Value = serde_json::from_str(&raw).expect("manifest should still be valid json");
    assert!(json.get("content").is_some(), "content must be present");
}

#[test]
fn base64_manifest_encodes_long_digests_only() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes-base64.json");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("--base64")
        .arg("--sha-256")
        .arg("--md5")
        .arg(&tree_dir)
        .assert()
        .success();

    let raw = fs::read_to_string(&output_manifest).expect("manifest should be readable");
    let json: Value = serde_json::from_str(&raw).expect("manifest should be valid json");
    let content = json
        .get("content")
        .and_then(Value::as_object)
        .expect("content should be an object");

    for digest_array in content.values() {
        let digests: Vec<&str> = digest_array
            .as_array()
            .expect("digest entry should be an array")
            .iter()
            .filter_map(Value::as_str)
            .collect();

        let sha256 = digests
            .iter()
            .find_map(|digest| digest.strip_prefix("sha-256:"))
            .expect("sha-256 digest should be present");
        assert_eq!(
            sha256.len(),
            44,
            "a 256 bit digest should be 44 base64 characters, got {sha256}"
        );
        assert!(
            sha256.ends_with('='),
            "base64 digest should be padded, got {sha256}"
        );

        let md5 = digests
            .iter()
            .find_map(|digest| digest.strip_prefix("md5:"))
            .expect("md5 digest should be present");
        assert_eq!(
            md5.len(),
            32,
            "a 128 bit digest should stay hexadecimal, got {md5}"
        );
        assert!(
            md5.chars().all(|character| character.is_ascii_hexdigit()),
            "a 128 bit digest should stay hexadecimal, got {md5}"
        );
    }
}

#[test]
fn verification_accepts_either_encoding() {
    let (temp, tree_dir) = copy_fixture_tree();
    let hex_manifest = temp.path().join("hashes-hex.json");
    let base64_manifest = temp.path().join("hashes-base64.json");

    for (manifest, extra_arguments) in [
        (&hex_manifest, Vec::new()),
        (&base64_manifest, vec!["--base64"]),
    ] {
        let mut command = Command::cargo_bin("hashtree").expect("binary should build");
        command.arg("create").arg("-o").arg(manifest);
        command.args(&extra_arguments);
        command.arg("--sha-256").arg(&tree_dir).assert().success();
    }

    // Both manifests must verify, whether or not base64 output is requested.
    for manifest in [&hex_manifest, &base64_manifest] {
        for extra_arguments in [Vec::new(), vec!["--base64"]] {
            let mut command = Command::cargo_bin("hashtree").expect("binary should build");
            command.arg("verify").arg("-i").arg(manifest);
            command.args(&extra_arguments);
            command
                .arg("--sha-256")
                .arg(&tree_dir)
                .assert()
                .success()
                .stdout(predicate::str::contains("*** PASSED VERIFICATION ***"));
        }
    }
}

#[test]
fn base64_old_style_roundtrip_verification_passes() {
    let (temp, tree_dir) = copy_fixture_tree();
    let output_manifest = temp.path().join("hashes-old-base64.txt");

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("create")
        .arg("-o")
        .arg(&output_manifest)
        .arg("-s")
        .arg("old")
        .arg("--base64")
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success();

    let raw = fs::read_to_string(&output_manifest).expect("old-style output should be readable");
    assert!(
        raw.contains('='),
        "old-style base64 output should contain padded digests"
    );

    Command::cargo_bin("hashtree")
        .expect("binary should build")
        .arg("verify")
        .arg("-i")
        .arg(&output_manifest)
        .arg("-s")
        .arg("old")
        .arg("--sha-256")
        .arg(&tree_dir)
        .assert()
        .success()
        .stdout(predicate::str::contains("*** PASSED VERIFICATION ***"));
}

#[test]
fn verify_exits_one_when_a_file_is_added() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = create_manifest(&temp, &tree_dir);
    fs::write(tree_dir.join("added.txt"), "new file\n").expect("should add a file");

    verify(&manifest, &tree_dir)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Verification failed"));
}

#[test]
fn verify_exits_one_when_a_file_is_removed() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = create_manifest(&temp, &tree_dir);
    fs::remove_file(tree_dir.join("alpha.txt")).expect("should remove a file");

    verify(&manifest, &tree_dir).assert().code(1);
}

#[test]
fn zero_jobs_exits_with_code_3() {
    let (temp, tree_dir) = copy_fixture_tree();

    hashtree()
        .arg("create")
        .arg("-o")
        .arg(temp.path().join("hashes.json"))
        .arg("--jobs")
        .arg("0")
        .arg(&tree_dir)
        .assert()
        .code(3);
}

#[test]
fn unsupported_style_exits_with_code_4() {
    let (temp, tree_dir) = copy_fixture_tree();

    hashtree()
        .arg("create")
        .arg("-o")
        .arg(temp.path().join("hashes.yaml"))
        .arg("--style")
        .arg("yaml")
        .arg(&tree_dir)
        .assert()
        .code(4);
}

#[test]
fn xml_style_exits_with_code_5() {
    let (temp, tree_dir) = copy_fixture_tree();

    hashtree()
        .arg("create")
        .arg("-o")
        .arg(temp.path().join("hashes.xml"))
        .arg("--style")
        .arg("xml")
        .arg(&tree_dir)
        .assert()
        .code(5);
}

#[test]
fn missing_input_path_exits_with_code_6() {
    let temp = tempfile::tempdir().expect("temp dir creation should succeed");

    hashtree()
        .arg("create")
        .arg("-o")
        .arg(temp.path().join("hashes.json"))
        .arg(temp.path().join("does-not-exist"))
        .assert()
        .code(6);
}

#[test]
fn invalid_old_style_header_exits_with_code_8() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = temp.path().join("hashes.txt");
    fs::write(&manifest, "not a manifest\n").expect("should write manifest");

    hashtree()
        .arg("verify")
        .arg("-i")
        .arg(&manifest)
        .arg("--style")
        .arg("old")
        .arg(&tree_dir)
        .assert()
        .code(8);
}

#[test]
fn invalid_case_manifest_exits_with_code_9() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = temp.path().join("hashes.jsonld");
    fs::write(&manifest, "[]").expect("should write manifest");

    hashtree()
        .arg("verify")
        .arg("-i")
        .arg(&manifest)
        .arg("--style")
        .arg("case")
        .arg(&tree_dir)
        .assert()
        .code(9);
}

#[test]
fn corrupt_json_manifest_exits_with_code_10() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = temp.path().join("hashes.json");
    fs::write(&manifest, "{").expect("should write manifest");

    verify(&manifest, &tree_dir).assert().code(10);
}

#[test]
fn missing_manifest_exits_with_code_13() {
    let (temp, tree_dir) = copy_fixture_tree();

    verify(&temp.path().join("missing.json"), &tree_dir)
        .assert()
        .code(13);
}

#[test]
fn unknown_argument_exits_with_code_2() {
    hashtree().arg("create").arg("--md2").assert().code(2);
}

#[test]
fn old_style_roundtrip_passes_with_all_algorithms() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = temp.path().join("hashes-old.txt");

    hashtree()
        .args(["create", "-s", "old", "--all", "-o"])
        .arg(&manifest)
        .arg(&tree_dir)
        .assert()
        .success();

    hashtree()
        .args(["verify", "-s", "old", "--sha-512", "-i"])
        .arg(&manifest)
        .arg(&tree_dir)
        .assert()
        .success()
        .stdout(predicate::str::contains("*** PASSED VERIFICATION ***"));
}

#[test]
fn verify_report_lists_only_changed_files_when_manifest_has_more_algorithms() {
    let (temp, tree_dir) = copy_fixture_tree();
    let manifest = temp.path().join("hashes.json");
    hashtree()
        .args(["create", "--md5", "--sha-256", "-o"])
        .arg(&manifest)
        .arg(&tree_dir)
        .assert()
        .success();
    fs::write(tree_dir.join("alpha.txt"), "changed\n").expect("should change a file");

    verify(&manifest, &tree_dir)
        .assert()
        .code(1)
        .stdout(predicate::str::contains("alpha.txt"))
        .stdout(predicate::str::contains("beta.txt").not())
        .stdout(predicate::str::contains("gamma.txt").not());
}

#[cfg(unix)]
#[test]
fn create_exits_14_when_a_file_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;

    let (temp, tree_dir) = copy_fixture_tree();
    let unreadable = tree_dir.join("unreadable.txt");
    fs::write(&unreadable, "secret\n").expect("should write a file");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))
        .expect("should change permissions");
    if fs::read(&unreadable).is_ok() {
        return; // running as root: every file is readable
    }

    hashtree()
        .arg("create")
        .arg("-o")
        .arg(temp.path().join("hashes.json"))
        .arg(&tree_dir)
        .assert()
        .code(14)
        .stderr(predicate::str::contains(
            "1 files or directories could not be read",
        ));
}

#[cfg(unix)]
#[test]
fn create_hashes_readable_files_owned_by_someone_else() {
    use std::os::unix::fs::MetadataExt;

    let temp = tempfile::tempdir().expect("temp dir creation should succeed");
    let own_file = temp.path().join("own.txt");
    fs::write(&own_file, "mine\n").expect("should write a file");
    let foreign = Path::new("/etc/hosts");
    let (Ok(own), Ok(other)) = (fs::metadata(&own_file), fs::metadata(foreign)) else {
        return;
    };
    if own.uid() == other.uid() || fs::read(foreign).is_err() {
        return; // needs a readable file whose times we may not set
    }

    let manifest = temp.path().join("hashes.json");
    hashtree()
        .arg("create")
        .arg("-o")
        .arg(&manifest)
        .arg(foreign)
        .assert()
        .success();
    let written = fs::read_to_string(&manifest).expect("manifest should be readable");
    assert!(written.contains("/etc/hosts"), "got: {written}");
}

fn hashtree() -> Command {
    Command::cargo_bin("hashtree").expect("binary should build")
}

fn create_manifest(temp: &TempDir, tree_dir: &Path) -> PathBuf {
    let manifest = temp.path().join("hashes.json");
    hashtree()
        .arg("create")
        .arg("-o")
        .arg(&manifest)
        .arg(tree_dir)
        .assert()
        .success();
    manifest
}

fn verify(manifest: &Path, tree_dir: &Path) -> Command {
    let mut command = hashtree();
    command.arg("verify").arg("-i").arg(manifest).arg(tree_dir);
    command
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("basic_tree")
}

fn copy_fixture_tree() -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().expect("temp dir creation should succeed");
    let tree_dir = temp.path().join("tree");
    copy_dir_recursive(&fixture_root(), &tree_dir).expect("fixture copy should succeed");
    (temp, tree_dir)
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;

    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());

        if file_type.is_dir() {
            copy_dir_recursive(&source_path, &destination_path)?;
        } else {
            fs::copy(source_path, destination_path)?;
        }
    }

    Ok(())
}
