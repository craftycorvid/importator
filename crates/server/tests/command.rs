// SPDX-License-Identifier: GPL-3.0-or-later
//! The program's options and key file. None of these get as far as a request.

use std::process::{Command, Output};

fn importer_server(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_importer-server")).args(arguments).env("HOME", "/nonexistent").output().unwrap()
}

#[test]
fn a_missing_or_incomplete_key_file_is_explained() {
    let folder = tempfile::tempdir().unwrap();
    let (data, key) = (folder.path().join("data"), folder.path().join("blizzard.env"));
    let cases = [
        (None, "cannot read"),
        (Some("BLIZZARD_CLIENT_SECRET=hunter2\n"), "BLIZZARD_CLIENT_ID is missing"),
        (Some("BLIZZARD_CLIENT_ID=abc\nBLIZZARD_CLIENT_SECRET=\n"), "BLIZZARD_CLIENT_SECRET is missing"),
        (Some("hunter2"), "BLIZZARD_CLIENT_ID is missing"),
    ];
    for (contents, message) in cases {
        if let Some(contents) = contents {
            std::fs::write(&key, contents).unwrap();
        }
        let output = importer_server(&["--data", data.to_str().unwrap(), "--key", key.to_str().unwrap()]);
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{error}");
        assert!(error.contains(message) && error.contains("blizzard.env"), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
        assert!(!data.exists());
    }
}

#[test]
fn options_are_explained() {
    let help = importer_server(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("--data") && text.contains("--key"), "{text}");
    for wrong in [&["--nonsense"][..], &["--data"], &["extra"]] {
        let output = importer_server(wrong);
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}
