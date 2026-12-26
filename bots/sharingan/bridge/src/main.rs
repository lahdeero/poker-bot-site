use serde_json::Value;
use sharingan_bridge::{map_server_response, parse_request, post_act, prepare_for_server, Config};
use std::io::{self, BufRead, BufWriter, Write};
use std::process::ExitCode;
use std::time::Instant;

fn source_label(response: &Value, key: &str) -> String {
    response
        .get(key)
        .and_then(Value::as_str)
        .map(|value| value.chars().take(64).collect())
        .unwrap_or_else(|| "-".to_string())
}

fn main() -> ExitCode {
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("sharingan-adapter: fatal: {error}");
            return ExitCode::from(2);
        }
    };
    let stdin = io::stdin();
    let mut stdout = BufWriter::new(io::stdout().lock());
    for (index, line_result) in stdin.lock().lines().enumerate() {
        let line_number = index + 1;
        let line = match line_result {
            Ok(line) => line,
            Err(error) => {
                eprintln!("sharingan-adapter: request line {line_number}: cannot read stdin: {error}");
                return ExitCode::from(1);
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let started = Instant::now();
        let outcome: Result<Value, String> = (|| {
            let request = parse_request(&line)?;
            let prepared = prepare_for_server(&request, config.request_options)?;
            let response = post_act(&config, &prepared.act_request)?;
            let mut warnings: Vec<String> = Vec::new();
            let action = {
                let mut warn = |message: &str| warnings.push(message.to_string());
                map_server_response(&prepared, &response, &mut warn)?
            };
            if config.debug {
                for warning in &warnings {
                    eprintln!("sharingan-adapter: {}", warning.chars().take(240).collect::<String>());
                }
                eprintln!(
                    "sharingan-adapter: request={} hand={} action={} total={} source={} fallback={} elapsed_ms={:.1}",
                    request.request_id,
                    request.hand_id,
                    action.kind,
                    action
                        .total
                        .map(|total| total.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    source_label(&response, "source"),
                    source_label(&response, "fallback_reason"),
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            Ok(action.to_response_json(&request.request_id))
        })();
        match outcome {
            Ok(response) => {
                let write_result = serde_json::to_writer(&mut stdout, &response)
                    .map_err(|error| io::Error::new(io::ErrorKind::Other, error))
                    .and_then(|_| stdout.write_all(b"\n"))
                    .and_then(|_| stdout.flush());
                if let Err(error) = write_result {
                    eprintln!("sharingan-adapter: request line {line_number}: cannot write response: {error}");
                    return ExitCode::from(1);
                }
            }
            Err(error) => {
                eprintln!("sharingan-adapter: request line {line_number}: {error}");
                let _ = stdout.flush();
                return ExitCode::from(1);
            }
        }
    }
    let _ = stdout.flush();
    ExitCode::SUCCESS
}
