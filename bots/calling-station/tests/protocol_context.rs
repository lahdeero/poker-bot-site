use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

const FIXTURES: &str =
    include_str!("../../../documents/protocol/fixtures/context-cases.json");

#[test]
fn calling_station_ignores_optional_context_and_keeps_legacy_behavior() {
    let fixtures: Value = serde_json::from_str(FIXTURES).expect("fixtures JSON");
    let cases = fixtures["cases"].as_array().expect("cases array");

    let mut child = Command::new(env!("CARGO_BIN_EXE_calling-station"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn calling-station");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    for case in cases {
        let name = case["name"].as_str().unwrap();
        let request = &case["request"];
        serde_json::to_writer(&mut stdin, request).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();

        let mut line = String::new();
        let read = stdout.read_line(&mut line).unwrap();
        assert!(read > 0, "no response for {name}");
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["protocol_version"].as_u64(), Some(1), "{name}");
        assert_eq!(response["type"].as_str(), Some("decision"), "{name}");
        assert_eq!(
            response["request_id"].as_str(),
            request["request_id"].as_str(),
            "{name}"
        );
        assert_eq!(
            response["action"]["kind"].as_str(),
            case["expected_action"]["kind"].as_str(),
            "{name}"
        );
    }

    drop(stdin);
    let mut remaining = String::new();
    stdout.read_to_string(&mut remaining).unwrap();
    assert!(remaining.trim().is_empty(), "extra stdout: {remaining:?}");
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.stderr.is_empty());
}
