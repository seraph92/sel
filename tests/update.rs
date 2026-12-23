use sel::update::{
    UpdateOptions, Version, asset_name_for, normalize_tag, parse_args, parse_releases_json,
    parse_sha256_file,
};
use std::ffi::OsString;

#[test]
fn semver_parse_and_compare() {
    let v010 = Version::parse("0.1.0").unwrap();
    let v010_v = Version::parse("v0.1.0").unwrap();
    let v020 = Version::parse("v0.2.0").unwrap();
    let v021 = Version::parse("0.2.1").unwrap();
    let v100_rc1 = Version::parse("v1.0.0-rc.1").unwrap();
    let v100_rc2 = Version::parse("v1.0.0-rc.2").unwrap();
    let v100 = Version::parse("v1.0.0").unwrap();
    let v100_build = Version::parse("v1.0.0+build.42").unwrap();

    assert_eq!(v010, v010_v);
    assert!(v010 < v020);
    assert!(v020 < v021);
    assert!(v021 < v100_rc1);
    assert!(v100_rc1 < v100_rc2);
    assert!(v100_rc2 < v100);
    assert_eq!(v100, v100_build);

    assert!(Version::parse("invalid").is_none());
    assert!(Version::parse("1.2").is_none());
    assert!(Version::parse("1.2.3.4").is_none());
    assert!(Version::parse("1.2.3-").is_none());
}

#[test]
fn normalize_tag_formats() {
    assert_eq!(normalize_tag("0.2.1").unwrap(), "v0.2.1");
    assert_eq!(normalize_tag("v0.2.1").unwrap(), "v0.2.1");
    assert_eq!(normalize_tag("V1.3.0-beta.1").unwrap(), "v1.3.0-beta.1");
    assert!(normalize_tag("not-a-version").is_err());
}

#[test]
fn platform_asset_mapping() {
    assert_eq!(
        asset_name_for("linux", "x86_64", "v0.2.1").as_deref(),
        Some("sel-v0.2.1-x86_64-unknown-linux-gnu.tar.gz")
    );
    assert_eq!(
        asset_name_for("linux", "aarch64", "0.2.1").as_deref(),
        Some("sel-v0.2.1-aarch64-unknown-linux-gnu.tar.gz")
    );
    assert_eq!(
        asset_name_for("macos", "aarch64", "v0.2.1").as_deref(),
        Some("sel-v0.2.1-aarch64-apple-darwin.tar.gz")
    );
    assert_eq!(
        asset_name_for("darwin", "x86_64", "v0.2.1").as_deref(),
        Some("sel-v0.2.1-x86_64-apple-darwin.tar.gz")
    );
    assert_eq!(
        asset_name_for("windows", "x86_64", "v0.2.1").as_deref(),
        Some("sel-v0.2.1-x86_64-pc-windows-msvc.zip")
    );
    assert!(asset_name_for("linux", "riscv64", "v0.2.1").is_none());
}

#[test]
fn parse_releases_array_and_single_object() {
    let single = r#"{
        "tag_name": "v0.3.0",
        "published_at": "2026-12-22T00:00:00Z",
        "draft": false,
        "prerelease": false,
        "assets": [{"name": "sel-v0.3.0-x86_64-unknown-linux-gnu.tar.gz", "tag_name": "ignored"}]
    }"#;
    let parsed = parse_releases_json(single).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].tag, "v0.3.0");
    assert_eq!(parsed[0].version, Version::parse("0.3.0").unwrap());
    assert!(!parsed[0].draft);
    assert!(!parsed[0].prerelease);

    let list = r#"[
        {"tag_name": "v0.2.0", "published_at": "2026-12-01T00:00:00Z", "draft": false, "prerelease": false},
        {"tag_name": "v0.1.0-alpha.1", "published_at": "2026-11-01T00:00:00Z", "draft": false, "prerelease": true},
        {"tag_name": "invalid-tag", "draft": false, "prerelease": false},
        {"tag_name": "v0.4.0", "draft": true, "prerelease": false}
    ]"#;
    let parsed = parse_releases_json(list).unwrap();
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].tag, "v0.2.0");
    assert!(parsed[1].prerelease);
    assert!(parsed[2].draft);
}

#[test]
fn parse_sha256_formats() {
    let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let content = format!("{hash}  sel-v0.2.1-x86_64-unknown-linux-gnu.tar.gz\n");
    assert_eq!(parse_sha256_file(&content).as_deref(), Some(hash));
    assert_eq!(
        parse_sha256_file(&hash.to_uppercase()).as_deref(),
        Some(hash)
    );
    assert!(parse_sha256_file("not-a-hash file.tar.gz").is_none());
}

#[test]
fn parse_update_cli_options() {
    let args = |xs: &[&str]| xs.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(
        parse_args(&args(&["--check"])).unwrap(),
        UpdateOptions {
            check_only: true,
            ..Default::default()
        }
    );
    assert_eq!(
        parse_args(&args(&["-l"])).unwrap(),
        UpdateOptions {
            list: true,
            ..Default::default()
        }
    );
    assert_eq!(
        parse_args(&args(&["--list"])).unwrap(),
        UpdateOptions {
            list: true,
            ..Default::default()
        }
    );
    assert_eq!(
        parse_args(&args(&["--force", "v0.2.1"])).unwrap(),
        UpdateOptions {
            force: true,
            target: Some("v0.2.1".into()),
            ..Default::default()
        }
    );
    assert!(parse_args(&args(&["--unknown"])).is_err());
    assert!(parse_args(&args(&["v0.1.0", "v0.2.0"])).is_err());
}
