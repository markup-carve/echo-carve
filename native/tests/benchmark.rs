//! The benchmark accepts the same source bytes as the bridge.

use std::fs;
use std::process::Command;

#[test]
fn renders_malformed_utf8() {
    let input = std::env::temp_dir().join(format!("echo-carve-bytes-{}.crv", std::process::id()));
    fs::write(&input, [0xff]).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_benchmark"))
        .arg(&input)
        .output()
        .unwrap();
    fs::remove_file(&input).unwrap();
    assert!(output.status.success());
    let total = "<p>\u{fffd}</p>".len() * 1_000;
    assert_eq!(output.stdout, format!("{total}\n").as_bytes());
}
