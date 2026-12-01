//! Latency bench for the Rust GeminiDecider against the live Decisions API.
//!
//! Reads bench/results.json (rows carry kana + the candidate list used in
//! the Python bench), replays each decision through GeminiDecider::choose,
//! and prints per-call latency statistics. The API key comes from the
//! GEMINI_API_KEY env var (the caller supplies the connector surrogate;
//! the real key never appears here).
//!
//! Run:
//!   cargo run --release -p ime-adapters --example d1_latency -- bench/results.json

use ime_adapters::GeminiDecider;
use ime_core::{ChoiceRequest, Decider};
use std::time::Instant;

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "bench/results.json".to_string());
    let text = std::fs::read_to_string(&path).expect("read results.json");
    let data: serde_json::Value = serde_json::from_str(&text).expect("parse results.json");
    let rows = data["rows"].as_array().expect("rows array");

    let mut decider = GeminiDecider::from_env().expect("GEMINI_API_KEY not set");
    decider.timeout_secs = 30;

    let mut latencies: Vec<f64> = Vec::new();
    let mut errors = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let kana = row["kana"].as_str().unwrap_or_default().to_string();
        let options: Vec<String> = row["candidates"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if options.len() < 2 {
            continue;
        }
        let req = ChoiceRequest {
            state: kana.clone(),
            instructions: "次の文のうち、文脈に合った正しい漢字表記の文はどれですか。"
                .to_string(),
            options,
        };
        let t0 = Instant::now();
        match decider.choose(&req) {
            Ok(ans) => {
                let dt = t0.elapsed().as_secs_f64();
                latencies.push(dt);
                println!(
                    "[{}/{}] {} -> o{} p={:.3} {:.3}s",
                    i + 1,
                    rows.len(),
                    kana.chars().take(16).collect::<String>(),
                    ans.index + 1,
                    ans.confidence(),
                    dt
                );
            }
            Err(e) => {
                errors += 1;
                println!("[{}/{}] ERROR {e}", i + 1, rows.len());
            }
        }
    }

    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if !latencies.is_empty() {
        let n = latencies.len();
        let mean = latencies.iter().sum::<f64>() / n as f64;
        let median = latencies[n / 2];
        let p90 = latencies[(n as f64 * 0.9) as usize];
        println!(
            "SUMMARY n={n} errors={errors} min={:.3} median={:.3} mean={:.3} p90={:.3} max={:.3}",
            latencies[0], median, mean, p90, latencies[n - 1]
        );
    } else {
        println!("SUMMARY no successful calls, errors={errors}");
    }
}
