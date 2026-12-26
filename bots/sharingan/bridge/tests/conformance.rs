use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const FIXTURES: &str = include_str!("fixtures/sharingan-conformance.json");
const BRIDGE_BIN: &str = env!("CARGO_BIN_EXE_sharingan-bridge");
const TOKEN: &str = "test-bearer-token";

#[derive(Clone, Debug)]
struct MockResponse {
    status: u16,
    body: String,
}

#[derive(Clone, Debug)]
struct CapturedRequest {
    head: String,
    body: Value,
}

struct MockServer {
    addr: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        listener
            .set_nonblocking(true)
            .expect("set mock listener nonblocking");
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
        let requests_clone = requests.clone();
        let stop_clone = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let Some(captured) = read_http_request(&mut stream) else {
                            continue;
                        };
                        requests_clone.lock().unwrap().push(captured.clone());
                        let response = queue
                            .lock()
                            .unwrap()
                            .pop_front()
                            .unwrap_or_else(default_fold_response);
                        let reason = match response.status {
                            200 => "OK",
                            422 => "Unprocessable Entity",
                            500 => "Internal Server Error",
                            _ => "Error",
                        };
                        let payload = format!(
                            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            response.status,
                            reason,
                            response.body.len(),
                            response.body
                        );
                        let _ = stream.write_all(payload.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn captured(&self) -> Vec<CapturedRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn default_fold_response() -> MockResponse {
    MockResponse {
        status: 200,
        body: json!({
            "action": {"type": "fold", "added": 0, "all_in": false},
            "source": "blueprint",
            "fallback_reason": null
        })
        .to_string(),
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<CapturedRequest> {
    let mut raw = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end;
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(index) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = index + 4;
            break;
        }
        if raw.len() > 1024 * 1024 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let content_length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while raw.len() < header_end + content_length {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..read]);
    }
    let body = serde_json::from_slice(&raw[header_end..header_end + content_length]).ok()?;
    Some(CapturedRequest { head, body })
}

fn fixture_data() -> Value {
    serde_json::from_str(FIXTURES).expect("valid fixture JSON")
}

fn spawn_bridge_with_timeout(
    url: &str,
    token: Option<&str>,
    debug: bool,
    timeout_ms: u64,
) -> std::process::Child {
    let mut command = Command::new(BRIDGE_BIN);
    command
        .env("SHARINGAN_API_URL", url)
        .env("SHARINGAN_BRIDGE_TIMEOUT_MS", timeout_ms.to_string())
        .env_remove("SHARINGAN_API_TOKEN")
        .env_remove("SHARINGAN_BRIDGE_SAMPLE")
        .env_remove("SHARINGAN_BRIDGE_SEED")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(token) = token {
        command.env("SHARINGAN_API_TOKEN", token);
    }
    if debug {
        command.env("SHARINGAN_ADAPTER_DEBUG", "1");
    }
    command.spawn().expect("spawn sharingan bridge")
}

fn spawn_bridge(url: &str, token: Option<&str>, debug: bool) -> std::process::Child {
    spawn_bridge_with_timeout(url, token, debug, 3000)
}

fn run_bridge_lines(url: &str, token: Option<&str>, lines: &[String], debug: bool) -> std::process::Output {
    let mut child = spawn_bridge(url, token, debug);
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for line in lines {
            writeln!(stdin, "{line}").expect("write request");
        }
        stdin.flush().expect("flush requests");
    }
    child.stdin.take();
    child.wait_with_output().expect("wait for bridge")
}

fn own_hole_cards(request: &Value) -> Vec<String> {
    let player_id = request["player_id"].as_str().unwrap();
    request["observation"]["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|player| player["id"].as_str() == Some(player_id))
        .unwrap()["hole_cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card.as_str().unwrap().to_string())
        .collect()
}

fn decimal(text: &str) -> i64 {
    text.parse().expect("decimal fixture amount")
}

fn validate_mapped_request(fixture: &Value, captured: &Value) {
    let request = &fixture["request"];
    let starting = request["hand"]["starting_stacks"].as_array().unwrap();
    let dealt: Vec<&Value> = starting
        .iter()
        .filter(|entry| decimal(entry["stack"].as_str().unwrap()) > 0)
        .collect();
    assert!(captured["players"].as_array().unwrap().len() == dealt.len());
    assert_eq!(
        captured["hole_cards"],
        json!(own_hole_cards(request)),
        "fixture {}",
        fixture["name"]
    );
    assert_eq!(
        captured["board"],
        request["observation"]["board"],
        "fixture {}",
        fixture["name"]
    );
    let players = captured["players"].as_array().unwrap();
    for (index, player) in players.iter().enumerate() {
        assert_eq!(player["seat"], json!(index));
        assert_eq!(player["in_hand"], json!(true));
    }
    let actions = request["hand"]["actions"].as_array().unwrap();
    let history = captured["history"].as_array().unwrap();
    assert_eq!(history.len(), actions.len(), "fixture {}", fixture["name"]);
    for (mapped, source) in history.iter().zip(actions) {
        let expected_type = match source["kind"].as_str().unwrap() {
            "post_small_blind" => "post_sb",
            "post_big_blind" => "post_bb",
            "fold" => "fold",
            "check" => "check",
            "call" => "call",
            "bet" => "bet",
            "raise_to" => "raise",
            "all_in" => "all_in",
            other => panic!("unexpected kind {other}"),
        };
        assert_eq!(mapped["type"], json!(expected_type));
        assert_eq!(mapped["street"], source["street"]);
        if matches!(expected_type, "fold" | "check") {
            assert!(mapped.get("to").is_none());
        } else {
            assert_eq!(
                mapped["to"],
                json!(decimal(source["total"].as_str().unwrap()))
            );
        }
    }
    assert_eq!(captured["options"]["include_probs"], json!(false));
    assert_eq!(captured["options"]["sample"], json!(false));
}

fn validate_protocol_action(fixture: &Value, action: &Value) {
    let request = &fixture["request"];
    let legal = &request["observation"]["legal_actions"];
    let kind = action["kind"].as_str().unwrap();
    match kind {
        "fold" => assert_eq!(legal["can_fold"], json!(true), "fixture {}", fixture["name"]),
        "check" => assert_eq!(legal["can_check"], json!(true), "fixture {}", fixture["name"]),
        "call" => assert_eq!(legal["can_call"], json!(true), "fixture {}", fixture["name"]),
        "all_in" => {
            assert!(legal["max_raise_to"].is_string(), "fixture {}", fixture["name"]);
        }
        "bet" | "raise_to" => {
            let total = decimal(action["total"].as_str().expect("total string"));
            let min = decimal(legal["min_raise_to"].as_str().expect("min"));
            let max = decimal(legal["max_raise_to"].as_str().expect("max"));
            assert!(
                total >= min && total <= max,
                "fixture {} action {action} outside [{min}, {max}]",
                fixture["name"]
            );
            let current_bet = request["observation"]["players"]
                .as_array()
                .unwrap()
                .iter()
                .map(|player| decimal(player["street_contribution"].as_str().unwrap()))
                .max()
                .unwrap_or(0);
            if kind == "bet" {
                assert_eq!(current_bet, 0, "fixture {}", fixture["name"]);
            } else {
                assert!(current_bet > 0, "fixture {}", fixture["name"]);
            }
        }
        other => panic!("unexpected protocol action kind {other}"),
    }
}

#[test]
fn valid_fixtures_round_trip_through_mock_server() {
    let fixtures = fixture_data();
    let valid_cases = fixtures["valid_cases"].as_array().unwrap();
    let server = MockServer::start(Vec::new());
    let lines: Vec<String> = valid_cases
        .iter()
        .map(|fixture| fixture["request"].to_string())
        .collect();
    let output = run_bridge_lines(&server.addr, Some(TOKEN), &lines, true);
    assert!(
        output.status.success(),
        "bridge failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains(TOKEN));
    let responses: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("response JSON line"))
        .collect();
    assert_eq!(responses.len(), valid_cases.len());
    let captured = server.captured();
    assert_eq!(captured.len(), valid_cases.len());
    for ((fixture, response), captured) in valid_cases
        .iter()
        .zip(responses.iter())
        .zip(captured.iter())
    {
        assert_eq!(response["protocol_version"], json!(1));
        assert_eq!(response["type"], json!("decision"));
        assert_eq!(
            response["request_id"],
            fixture["request"]["request_id"],
            "fixture {}",
            fixture["name"]
        );
        assert_eq!(response["action"]["kind"], json!("fold"));
        validate_mapped_request(fixture, &captured.body);
        assert!(
            captured
                .head
                .to_ascii_lowercase()
                .contains(&format!("authorization: bearer {}", TOKEN.to_ascii_lowercase())),
            "missing bearer auth header"
        );
    }
}

#[test]
fn privacy_opponent_cards_and_secrets_never_leave_the_adapter() {
    let mut request = fixture_data()["valid_cases"][0]["request"].clone();
    request["observation"]["players"][0]["hole_cards"] = json!(["2c", "2d"]);
    request["observation"]["players"][1]["hole_cards"] = json!(["As", "Kd"]);
    assert_eq!(request["player_id"], json!("102"));
    let server = MockServer::start(Vec::new());
    let output = run_bridge_lines(
        &server.addr,
        Some(TOKEN),
        &[request.to_string()],
        true,
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let captured = server.captured();
    assert_eq!(captured.len(), 1);
    let body_text = captured[0].body.to_string();
    assert_eq!(captured[0].body["hole_cards"], json!(["As", "Kd"]));
    assert!(!body_text.contains("2c"));
    assert!(!body_text.contains("2d"));
    for private in ["As", "Kd", "2c", "2d", TOKEN] {
        assert!(!stderr.contains(private), "stderr leaked {private}");
        assert!(!stdout.contains(private), "stdout leaked {private}");
    }
}

#[test]
fn malformed_requests_fail_nonzero_without_calling_server() {
    let fixtures = fixture_data();
    let malformed = fixtures["malformed_lines"].as_array().unwrap();
    let server = MockServer::start(Vec::new());
    for case in malformed {
        let line = case["line"].as_str().unwrap().to_string();
        let output = run_bridge_lines(&server.addr, Some(TOKEN), &[line], false);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "malformed case {} unexpectedly succeeded",
            case["name"]
        );
        assert_eq!(output.status.code(), Some(1), "malformed case {}", case["name"]);
        assert!(stdout.is_empty(), "malformed case {} wrote stdout: {stdout}", case["name"]);
        assert!(
            stderr.contains("sharingan-adapter"),
            "malformed case {} missing stderr diagnostic",
            case["name"]
        );
    }
    assert_eq!(
        server.captured().len(),
        0,
        "malformed requests should be rejected before contacting sharingan-serve"
    );
}

#[test]
fn server_errors_and_unavailable_server_fail_explicitly() {
    let synthetic = fixture_data()["valid_cases"][0]["request"].to_string();
    let server = MockServer::start(vec![MockResponse {
        status: 422,
        body: json!({
            "error": {"code": "not_hero_turn", "message": "seat 1 is to act", "details": {"to_act_seat": 1}}
        })
        .to_string(),
    }]);
    let output = run_bridge_lines(&server.addr, Some(TOKEN), &[synthetic.clone()], false);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("HTTP 422"), "stderr: {stderr}");
    assert!(stderr.contains("not_hero_turn"), "stderr: {stderr}");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_addr = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let output = run_bridge_lines(&closed_addr, Some(TOKEN), &[synthetic], false);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("could not connect"), "stderr: {stderr}");
}

#[test]
fn slow_server_hits_bridge_timeout_with_sanitized_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer);
            thread::sleep(Duration::from_millis(500));
        }
    });
    let mut child = spawn_bridge_with_timeout(&addr, Some(TOKEN), false, 80);
    let line = fixture_data()["valid_cases"][0]["request"].to_string();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }
    child.stdin.take();
    let output = child.wait_with_output().unwrap();
    let _ = handle.join();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("failed to read act response") || stderr.contains("timed out"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains(TOKEN));
}

#[test]
fn real_sharingan_server_conformance() {
    let Ok(url) = std::env::var("SHARINGAN_TEST_URL") else {
        eprintln!("SKIPPED: set SHARINGAN_TEST_URL to run against a live sharingan-serve");
        return;
    };
    let token = std::env::var("SHARINGAN_TEST_TOKEN").ok();
    let fixtures = fixture_data();
    let valid_cases = fixtures["valid_cases"].as_array().unwrap();
    let lines: Vec<String> = valid_cases
        .iter()
        .map(|fixture| fixture["request"].to_string())
        .collect();
    let output = run_bridge_lines(&url, token.as_deref(), &lines, false);
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(output.status.success(), "bridge failed: {stderr}");
    assert!(stderr.is_empty(), "unexpected stderr: {stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("response JSON line"))
        .collect();
    assert_eq!(
        responses.len(),
        valid_cases.len(),
        "expected one response per request"
    );
    for (fixture, response) in valid_cases.iter().zip(responses.iter()) {
        assert_eq!(
            response["protocol_version"],
            json!(1),
            "fixture {}",
            fixture["name"]
        );
        assert_eq!(response["type"], json!("decision"), "fixture {}", fixture["name"]);
        assert_eq!(
            response["request_id"],
            fixture["request"]["request_id"],
            "fixture {}",
            fixture["name"]
        );
        let action = response
            .get("action")
            .unwrap_or_else(|| panic!("fixture {} missing action", fixture["name"]));
        validate_protocol_action(fixture, action);
    }
}
