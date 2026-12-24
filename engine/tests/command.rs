use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
fn run(args: &[&str], data: &[u8]) -> std::process::Output {
    let mut p = Command::new(env!("CARGO_BIN_EXE_plus-tune"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(data).unwrap();
    p.wait_with_output().unwrap()
}
#[test]
fn strict_json_contract() {
    let bad = run(&[], br#"{"mod":"static"}"#);
    assert!(!bad.status.success() && bad.stdout.is_empty());
    let seed = json!({"mode":"motionSetpoint","targets":[12,24,48],"maxVelocity":60,"timeConstant":0.2,
        "deadzone":5,"dt":0.01,"maxOutput":80,"duration":4,"initial":{"kp":8,"ki":0,"kd":4},"budget":40});
    let o = run(&[], &serde_json::to_vec(&seed).unwrap());
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["score"].as_f64().unwrap() <= v["baselineScore"].as_f64().unwrap());
    assert_eq!(v["knots"].as_array().unwrap().len(), 3);
    assert_eq!(v["trials"].as_array().unwrap().len(), 3);
    assert_eq!(v["validationTrials"].as_array().unwrap().len(), 2);
    assert_eq!(
        v["trials"][0]["baselineSamples"].as_array().unwrap().len(),
        401
    );
}
#[test]
fn identify_then_tune() {
    let o = run(
        &["--identify"],
        include_bytes!("../../bridge/synthetic-step.csv"),
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let fit: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(fit["fitR2"].as_f64().unwrap() > 0.95);
    let r = json!({"mode":"errorMagnitude","targets":[6,18,36],"maxVelocity":fit["maxVelocity"],
        "timeConstant":fit["timeConstant"],"deadzone":fit["deadzone"],"dt":0.01,"maxOutput":75,
        "duration":4,"initial":{"kp":3,"ki":0,"kd":4},"budget":80});
    let tuned = run(&[], &serde_json::to_vec(&r).unwrap());
    assert!(
        tuned.status.success(),
        "{}",
        String::from_utf8_lossy(&tuned.stderr)
    );
    let result: Value = serde_json::from_slice(&tuned.stdout).unwrap();
    assert_eq!(result["knots"][0]["setpoint"].as_f64(), Some(0.0));
    assert!(result["score"].as_f64().unwrap() < result["baselineScore"].as_f64().unwrap());
}
