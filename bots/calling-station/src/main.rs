use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn decide(request: &Value) -> Result<Value, String> {
    let version = request
        .get("protocol_version")
        .and_then(Value::as_u64)
        .ok_or("missing numeric protocol_version")?;
    if version != 1 {
        return Err(format!("unsupported protocol_version: {version}"));
    }
    if request.get("type").and_then(Value::as_str) != Some("decision_request") {
        return Err("type must be decision_request".into());
    }
    let request_id = request
        .get("request_id")
        .and_then(Value::as_str)
        .ok_or("missing string request_id")?;
    let legal = request
        .pointer("/observation/legal_actions")
        .ok_or("missing observation.legal_actions")?;

    // Calling station policy: take the free check when available; otherwise call.
    let action = if legal.get("can_check").and_then(Value::as_bool) == Some(true) {
        json!({ "kind": "check" })
    } else if legal.get("can_call").and_then(Value::as_bool) == Some(true) {
        json!({ "kind": "call" })
    } else {
        return Err("neither check nor call is legal for this request".into());
    };

    Ok(json!({
        "protocol_version": 1,
        "type": "decision",
        "request_id": request_id,
        "action": action
    }))
}

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for (line_number, line) in stdin.lock().lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line)
            .map_err(|error| error.to_string())
            .and_then(|request| decide(&request))
        {
            Ok(response) => response,
            Err(error) => {
                eprintln!("calling-station: request line {}: {error}", line_number + 1);
                return Err(io::Error::new(io::ErrorKind::InvalidData, error));
            }
        };
        serde_json::to_writer(&mut stdout, &response)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}
