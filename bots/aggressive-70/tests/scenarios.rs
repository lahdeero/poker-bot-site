use aggressive_70::config::PolicyConfig;
use aggressive_70::observation::{parse_request, DecisionAction, Observation};
use aggressive_70::AggressiveBot;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures/scenarios.json")).expect("valid fixtures JSON")
}

fn action_from_json(action: &Value) -> DecisionAction {
    let kind = action
        .get("kind")
        .and_then(Value::as_str)
        .expect("action kind");
    let total = |key: &str| -> u64 {
        action
            .get(key)
            .or_else(|| action.get("total"))
            .and_then(Value::as_str)
            .expect("total string")
            .parse()
            .expect("decimal total")
    };
    match kind {
        "fold" => DecisionAction::Fold,
        "check" => DecisionAction::Check,
        "call" => DecisionAction::Call,
        "bet" => DecisionAction::Bet {
            total: total("total"),
        },
        "raise_to" => DecisionAction::RaiseTo {
            total: total("total"),
        },
        "all_in" => DecisionAction::AllIn,
        other => panic!("unknown action kind {other}"),
    }
}

fn find_scenario<'a>(fixtures: &'a Value, name: &str) -> &'a Value {
    fixtures["scenarios"]
        .as_array()
        .unwrap()
        .iter()
        .find(|scenario| scenario["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("missing scenario {name}"))
}

fn validate_response(request: &Value, response: &Value) {
    assert_eq!(response["protocol_version"].as_u64(), Some(1));
    assert_eq!(response["type"].as_str(), Some("decision"));
    assert_eq!(
        response["request_id"].as_str(),
        request["request_id"].as_str()
    );
    let parsed = parse_request(request).expect("fixture request parses");
    let action = action_from_json(&response["action"]);
    parsed
        .observation
        .validate_action(action)
        .expect("response action is legal");
}

fn assert_expected(response: &Value, expected: &Value) {
    if let Some(kind) = expected.get("kind").and_then(Value::as_str) {
        assert_eq!(
            response["action"]["kind"].as_str(),
            Some(kind),
            "unexpected action: {response}"
        );
    }
    if let Some(total) = expected.get("total").and_then(Value::as_u64) {
        assert_eq!(
            response["action"]["total"].as_str(),
            Some(total.to_string().as_str()),
            "unexpected total: {response}"
        );
    }
}

#[test]
fn protocol_process_handles_all_deterministic_scenarios() {
    let fixtures = fixtures();
    let scenarios = fixtures["scenarios"].as_array().expect("scenarios array");
    assert!(!scenarios.is_empty());

    let mut child = Command::new(env!("CARGO_BIN_EXE_aggressive-70"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn aggressive-70");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut request_count = 0usize;

    for scenario in scenarios {
        let name = scenario["name"].as_str().unwrap();
        let steps = scenario["steps"].as_array().expect("steps array");
        for (index, step) in steps.iter().enumerate() {
            let request = &step["request"];
            assert_eq!(request["protocol_version"].as_u64(), Some(1));
            serde_json::to_writer(&mut stdin, request).expect("write request");
            stdin.write_all(b"\n").expect("newline");
            stdin.flush().expect("flush");
            request_count += 1;

            let mut line = String::new();
            let read = stdout.read_line(&mut line).expect("read response");
            assert!(
                read > 0,
                "bot exited before response for {name} step {index}"
            );
            let response: Value = serde_json::from_str(&line).unwrap_or_else(|error| {
                panic!("invalid response JSON for {name}: {error}: {line:?}")
            });
            validate_response(request, &response);
            if let Some(expected) = step.get("expected") {
                assert_expected(&response, expected);
            }
        }
    }
    assert_eq!(request_count, 44);

    drop(stdin);
    let mut remaining = String::new();
    stdout.read_to_string(&mut remaining).expect("drain stdout");
    assert!(
        remaining.trim().is_empty(),
        "bot emitted extra stdout: {remaining:?}"
    );
    let output = child.wait_with_output().expect("wait for bot");
    assert!(
        output.status.success(),
        "bot failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn malformed_request_fails_loudly_without_fallback_response() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aggressive-70"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn aggressive-70");
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({
                "protocol_version": 2,
                "type": "decision_request",
                "request_id": "bad-1"
            })
        )
        .unwrap();
        stdin.flush().unwrap();
    }
    let output = child.wait_with_output().expect("wait");
    assert!(
        !output.status.success(),
        "malformed request must exit non-zero"
    );
    assert!(
        output.stdout.is_empty(),
        "malformed request must not produce a fallback response"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unsupported protocol_version"),
        "stderr should explain the problem: {stderr}"
    );
}

#[test]
fn premium_tier_configuration_opens_tt_and_aq_three_bets() {
    let fixtures = fixtures();
    let tt_step = &find_scenario(&fixtures, "button_flat_calls_tt_vs_open_default")["steps"][0];
    let aq_step = &find_scenario(&fixtures, "button_flat_calls_aqo_vs_open_default")["steps"][0];

    let default = PolicyConfig::default();
    let mut wider = default.clone();
    wider.premium.include_tt = true;
    wider.premium.include_aq = true;

    for (step, expected_default, expected_wider) in [
        (
            tt_step,
            DecisionAction::Call,
            DecisionAction::RaiseTo { total: 18 },
        ),
        (
            aq_step,
            DecisionAction::Call,
            DecisionAction::RaiseTo { total: 18 },
        ),
    ] {
        let parsed = parse_request(&step["request"]).unwrap();
        let mut bot_default = AggressiveBot::new(default.clone());
        assert_eq!(
            bot_default.decide(&parsed.observation).unwrap(),
            expected_default
        );
        let mut bot_wider = AggressiveBot::new(wider.clone());
        assert_eq!(
            bot_wider.decide(&parsed.observation).unwrap(),
            expected_wider
        );
    }
}

#[test]
fn opponent_hole_cards_are_ignored_by_parser_and_policy() {
    let fixtures = fixtures();
    let scenario = find_scenario(&fixtures, "privacy_extra_opponent_cards_ignored");
    let privacy_request = &scenario["steps"][1]["request"];
    let mut ordinary = privacy_request.clone();
    for player in ordinary["observation"]["players"].as_array_mut().unwrap() {
        if player["id"] != privacy_request["player_id"] {
            player["hole_cards"] = Value::Null;
        }
    }

    let parsed_ordinary = parse_request(&ordinary).unwrap();
    let parsed_privacy = parse_request(privacy_request).unwrap();
    assert!(parsed_privacy
        .observation
        .players
        .iter()
        .enumerate()
        .all(
            |(index, player)| index == parsed_privacy.observation.own_index
                || player.hole_cards.is_none()
        ));

    let mut bot_a = AggressiveBot::new(PolicyConfig::default());
    let mut bot_b = AggressiveBot::new(PolicyConfig::default());
    assert_eq!(
        bot_a.decide(&parsed_ordinary.observation).unwrap(),
        bot_b.decide(&parsed_privacy.observation).unwrap()
    );
}

#[test]
fn hand_change_resets_position_memory_and_widens_range() {
    let fixtures = fixtures();
    let utg_request = &find_scenario(&fixtures, "utg_folds_a2o")["steps"][0]["request"];
    let mut btn_request =
        find_scenario(&fixtures, "button_opens_a2o")["steps"][0]["request"].clone();
    btn_request["game_id"] = Value::String("new-hand-game".into());
    btn_request["hand_id"] = Value::String("999".into());
    let mut bot = AggressiveBot::new(PolicyConfig::default());
    let first = parse_request(utg_request).unwrap();
    let second = parse_request(&btn_request).unwrap();
    assert_eq!(
        bot.decide(&first.observation).unwrap(),
        DecisionAction::Fold
    );
    assert_eq!(
        bot.decide(&second.observation).unwrap(),
        DecisionAction::RaiseTo { total: 5 }
    );
}

fn observation_from_value(request: &Value) -> Observation {
    parse_request(request).unwrap().observation
}

#[test]
fn all_in_legality_follows_authoritative_bounds() {
    let fixtures = fixtures();
    let request = &find_scenario(&fixtures, "utg_opens_aa")["steps"][0]["request"];
    let observation = observation_from_value(request);
    assert!(observation.validate_action(DecisionAction::AllIn).is_ok());

    let mut short = request.clone();
    short["observation"]["players"][3]["stack"] = Value::String("2".into());
    short["observation"]["legal_actions"]["max_raise_to"] = Value::String("2".into());
    // With an outstanding call of 2 and a stack of 2, all-in cannot exceed the current bet.
    let short_observation = observation_from_value(&short);
    assert!(short_observation
        .validate_action(DecisionAction::AllIn)
        .is_err());
}
