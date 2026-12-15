//! Streaming diagnostic bridge: one API request / response per line.
use std::io::{self, BufRead};
fn main() {
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let output = match locus_core::api::execute_json(&line) {
            Ok(output) => output,
            Err(error) => serde_json::json!({"error": error}).to_string(),
        };
        println!("{output}");
    }
}
