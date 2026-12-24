mod identify;
use plus_tune::optimizer;

use std::{
    env,
    io::{self, Read},
};

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.as_slice() == ["--help"] || args.as_slice() == ["-h"] {
        println!("plus-tune [--identify]\nTune: read one JSON request from stdin and print one JSON result.\n--identify: read CSV (time,position,output) and print fitted plant JSON.");
        return Ok(());
    }
    let fit = args.as_slice() == ["--identify"];
    if !args.is_empty() && !fit {
        return Err("usage: plus-tune [--identify] < input".into());
    }
    let limit = if fit { 4 * 1024 * 1024 } else { 64 * 1024 };
    let mut buf = Vec::new();
    io::stdin()
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > limit {
        return Err(format!("Input exceeds the {} byte limit", limit));
    }
    let out = io::stdout();
    let mut out = out.lock();
    if fit {
        let csv = std::str::from_utf8(&buf).map_err(|_| "Expected UTF-8 CSV")?;
        let plant = identify::identify(csv)?;
        serde_json::to_writer(&mut out, &plant).map_err(|e| e.to_string())?;
    } else {
        let request =
            serde_json::from_slice(&buf).map_err(|e| format!("Invalid tuning request: {e}"))?;
        let response = optimizer::tune(&request)?;
        serde_json::to_writer(&mut out, &response).map_err(|e| e.to_string())?;
    }
    use std::io::Write;
    writeln!(&mut out).map_err(|e| e.to_string())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(2);
    }
}
