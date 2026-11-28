use serde_json::json;
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, command: &str, extra: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_boundary-gate"))
        .current_dir(dir)
        .args([
            command,
            "--schema",
            "alternate.xml",
            "--policy",
            "policy.json",
            "--out-dir",
            "generated files",
        ])
        .args(extra)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn alternate_contract_is_used_by_both_compiled_implementations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let schema = include_str!("../schema/order-entry.xml")
        .replace("id=\"1\" version=\"1\"", "id=\"42\" version=\"9\"")
        .replace("name=\"Setup\" id=\"1\"", "name=\"Setup\" id=\"71\"")
        .replace("name=\"NewOrder\" id=\"2\"", "name=\"NewOrder\" id=\"72\"");
    fs::write(dir.join("alternate.xml"), schema).unwrap();
    let mut policy = json!({
        "allowed_instruments": [37], "max_quantity": 1, "min_price": 500, "max_price": 800,
        "max_notional": 500, "max_orders_per_window": 1, "order_id_capacity": 1
    });
    for (max_notional, expected) in [
        (500, "first input to output handshake [42] cycles."),
        (499, "0 packets delivered."),
    ] {
        policy["max_notional"] = json!(max_notional);
        fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
        run(dir, "generate", &[]);
        let report = run(dir, "simulate", &["--seed", "17", "--groups", "2"]);
        assert!(
            report.contains("PASS") && report.contains(expected),
            "{report}"
        );
    }
}
