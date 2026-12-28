use pbs_1::protocol::{parse_request, DecisionAction};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

const CONTEXT_FIXTURES: &str =
    include_str!("../../../documents/protocol/fixtures/context-cases.json");

fn parse_action(value: &Value) -> DecisionAction {
    match value["kind"].as_str().expect("action kind") {
        "fold" => DecisionAction::Fold,
        "check" => DecisionAction::Check,
        "call" => DecisionAction::Call,
        "all_in" => DecisionAction::AllIn,
        "bet" => DecisionAction::Bet {
            total: value["total"].as_str().unwrap().parse().unwrap(),
        },
        "raise_to" => DecisionAction::RaiseTo {
            total: value["total"].as_str().unwrap().parse().unwrap(),
        },
        other => panic!("unknown action kind {other}"),
    }
}

fn validate_response(request: &Value, response: &Value) {
    assert_eq!(response["protocol_version"].as_u64(), Some(1));
    assert_eq!(response["type"].as_str(), Some("decision"));
    assert_eq!(
        response["request_id"].as_str(),
        request["request_id"].as_str()
    );
    let parsed = parse_request(request).expect("request parses");
    parsed
        .observation
        .validate_action(parse_action(&response["action"]))
        .expect("response action legal");
}

#[test]
fn accepts_all_protocol_context_and_legacy_fixtures() {
    let fixtures: Value = serde_json::from_str(CONTEXT_FIXTURES).unwrap();
    let cases = fixtures["cases"].as_array().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pbs-1"))
        .env("PBS1_DETERMINISTIC", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    for case in cases {
        let request = &case["request"];
        serde_json::to_writer(&mut stdin, request).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        let read = stdout.read_line(&mut line).unwrap();
        assert!(read > 0, "bot exited before responding to {}", case["name"]);
        let response: Value = serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("invalid JSON {error}: {line}"));
        validate_response(request, &response);
    }
    drop(stdin);
    let mut remaining = String::new();
    stdout.read_to_string(&mut remaining).unwrap();
    assert!(remaining.trim().is_empty(), "extra stdout: {remaining:?}");
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "bot failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn malformed_request_fails_loudly_without_stdout() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pbs-1"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{{\"protocol_version\":2}}").unwrap();
        stdin.flush().unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("protocol_version"), "stderr: {stderr}");
}

#[test]
fn empty_stdin_exits_cleanly() {
    let output = Command::new(env!("CARGO_BIN_EXE_pbs-1"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn opponent_hole_cards_are_ignored_even_when_malformed() {
    let fixtures: Value = serde_json::from_str(CONTEXT_FIXTURES).unwrap();
    let base = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "legacy_without_context_call")
        .unwrap()["request"]
        .clone();
    let mut with_malformed_opponent = base.clone();
    let own_id = with_malformed_opponent["player_id"].clone();
    for player in with_malformed_opponent["observation"]["players"]
        .as_array_mut()
        .unwrap()
    {
        if player["id"] != own_id {
            player["hole_cards"] = serde_json::json!(["not-a-card", "??"]);
        }
    }
    let parsed_base = parse_request(&base).unwrap();
    let parsed_malformed = parse_request(&with_malformed_opponent).unwrap();
    assert!(parsed_malformed
        .observation
        .players
        .iter()
        .enumerate()
        .all(
            |(index, player)| index == parsed_malformed.observation.own_index
                || player.hole_cards.is_none()
        ));
    let mut bot_a = pbs_1::PbsBot::new(pbs_1::Config {
        deterministic: true,
        ..Default::default()
    });
    let mut bot_b = pbs_1::PbsBot::new(pbs_1::Config {
        deterministic: true,
        ..Default::default()
    });
    let action_a = bot_a.decide(&parsed_base.observation).unwrap();
    let action_b = bot_b.decide(&parsed_malformed.observation).unwrap();
    assert_eq!(action_a, action_b);
}

#[test]
fn preflop_aces_raise_and_trash_folds() {
    let fixtures: Value = serde_json::from_str(CONTEXT_FIXTURES).unwrap();
    let base = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "preflop_three_way_blinds_raise_to")
        .unwrap()["request"]
        .clone();

    let mut aces = base.clone();
    aces["request_id"] = serde_json::json!("aces");
    let aces_id = aces["player_id"].clone();
    for player in aces["observation"]["players"].as_array_mut().unwrap() {
        if player["id"] == aces_id {
            player["hole_cards"] = serde_json::json!(["As", "Ah"]);
        }
    }
    let mut trash = base;
    trash["request_id"] = serde_json::json!("trash");
    let trash_id = trash["player_id"].clone();
    for player in trash["observation"]["players"].as_array_mut().unwrap() {
        if player["id"] == trash_id {
            player["hole_cards"] = serde_json::json!(["7c", "2d"]);
        }
    }
    let parsed_aces = parse_request(&aces).unwrap();
    let parsed_trash = parse_request(&trash).unwrap();
    let mut bot = pbs_1::PbsBot::new(pbs_1::Config {
        deterministic: true,
        ..Default::default()
    });
    let action_aces = bot.decide(&parsed_aces.observation).unwrap();
    let action_trash = bot.decide(&parsed_trash.observation).unwrap();
    assert!(
        matches!(
            action_aces,
            DecisionAction::RaiseTo { .. } | DecisionAction::AllIn
        ),
        "aces should raise, got {action_aces:?}"
    );
    assert!(
        matches!(action_trash, DecisionAction::Fold | DecisionAction::Call),
        "trash should not raise, got {action_trash:?}"
    );
}

#[test]
fn flop_strong_hand_takes_aggressive_legal_action() {
    let fixtures: Value = serde_json::from_str(CONTEXT_FIXTURES).unwrap();
    let mut request = fixtures["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "flop_four_way_check_bet_call")
        .unwrap()["request"]
        .clone();
    // Make the acting player's hand a set on a dry board and give them the
    // action with no outstanding bet by replacing their cards and the board.
    request["observation"]["board"] = serde_json::json!(["As", "7d", "2c"]);
    let request_own_id = request["player_id"].clone();
    for player in request["observation"]["players"].as_array_mut().unwrap() {
        player["street_contribution"] = serde_json::json!("0");
        if player["id"] == request_own_id {
            player["hole_cards"] = serde_json::json!(["Ah", "Ad"]);
        }
    }
    request["observation"]["legal_actions"] = serde_json::json!({
        "to_call":"0","can_fold":true,"can_check":true,"can_call":false,
        "min_raise_to":"2","max_raise_to":"500"
    });
    request["observation"]["pot"] = serde_json::json!("8");
    let parsed = parse_request(&request).unwrap();
    let mut bot = pbs_1::PbsBot::new(pbs_1::Config {
        deterministic: true,
        ..Default::default()
    });
    let action = bot.decide(&parsed.observation).unwrap();
    parsed.observation.validate_action(action).unwrap();
    assert!(
        matches!(action, DecisionAction::Bet { .. } | DecisionAction::AllIn),
        "set should bet, got {action:?}"
    );
}
