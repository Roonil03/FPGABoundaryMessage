// Exercise the public record protocol through the installed filter's entry point.
#![cfg(unix)]
use std::io::{Read, Write};
use std::process::{Command, Stdio};

#[test]
fn forwards_whole_records_and_latches_control_plane_kill() {
    let temp = tempfile::tempdir().unwrap();
    let binary = temp.path().join("gate-filter");
    assert!(Command::new("c++")
        .args([
            "-std=c++17",
            "-Igenerated",
            "model/filter.cpp",
            "model/gate.cpp",
            "model/auth.cpp",
            "-lcrypto",
            "-o"
        ])
        .arg(&binary)
        .status()
        .unwrap()
        .success());
    let sample = Command::new(env!("CARGO_BIN_EXE_boundary-gate"))
        .arg("sample")
        .output()
        .unwrap();
    assert!(sample.status.success());
    let mut data = sample.stdout.as_slice();
    let mut records = Vec::new();
    while !data.is_empty() {
        let size = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        records.push(&data[..4 + size]);
        data = &data[4 + size..];
    }
    assert_eq!(records.len(), 3);
    let mut child = Command::new(&binary)
        .arg("--audit")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(records[1]).unwrap(); // order before setup
    input.write_all(records[0]).unwrap();
    input.write_all(records[1]).unwrap();
    let mut accepted = vec![0; records[1].len() - 4];
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut accepted)
        .unwrap();
    assert_eq!(accepted, &records[1][4..]); // delivery before EOF
    assert!(Command::new("kill")
        .args(["-USR1", &child.id().to_string()])
        .status()
        .unwrap()
        .success());
    input.write_all(records[2]).unwrap();
    drop(input);
    let outcome = child.wait_with_output().unwrap();
    assert!(outcome.status.success() && outcome.stdout.is_empty());
    assert_eq!(
        String::from_utf8(outcome.stderr).unwrap(),
        "1 UNARMED 0\n2 SETUP_ACCEPTED 0\n3 OK 41\n4 KILLED 0\n"
    );

    for invalid in [&[0, 0][..], &[0, 0, 0, 65], &records[0][..12]] {
        let mut child = Command::new(&binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(invalid).unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
}
