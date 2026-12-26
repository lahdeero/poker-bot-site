use aggressive_70::config::PolicyConfig;
use aggressive_70::observation::parse_request;
use aggressive_70::AggressiveBot;
use serde_json::Value;

const FIXTURES: &str =
    include_str!("../../../documents/protocol/fixtures/context-cases.json");

#[test]
fn aggressive_70_accepts_optional_context_and_legacy_fixtures() {
    let fixtures: Value = serde_json::from_str(FIXTURES).expect("fixtures JSON");
    let cases = fixtures["cases"].as_array().expect("cases array");
    assert!(!cases.is_empty());

    for case in cases {
        let name = case["name"].as_str().unwrap();
        let request = &case["request"];
        let parsed = parse_request(request).unwrap_or_else(|error| {
            panic!("context fixture {name} failed to parse: {error}")
        });
        let mut bot = AggressiveBot::new(PolicyConfig::default());
        let action = bot
            .decide(&parsed.observation)
            .unwrap_or_else(|error| panic!("context fixture {name} failed to decide: {error}"));
        parsed
            .observation
            .validate_action(action)
            .unwrap_or_else(|error| panic!("context fixture {name} produced illegal action {action:?}: {error}"));
        let response = parsed.observation.decision_response(&parsed.request_id, action);
        assert_eq!(response["protocol_version"].as_u64(), Some(1), "{name}");
        assert_eq!(response["type"].as_str(), Some("decision"), "{name}");
        assert_eq!(response["request_id"].as_str(), Some(parsed.request_id.as_str()), "{name}");
    }
}
