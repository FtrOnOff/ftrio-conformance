//! The cross-port conformance matrix driver.
//!
//! Reads a port registry (ports.json), then for every resolution fixture case feeds the case JSON to
//! each port's `conformance-resolve` subcommand on stdin and compares the JSON it prints to the
//! fixture's expected outcome. It emits a compatibility matrix: which ports pass which fixture files,
//! and every mismatch. Exit is non-zero if any port fails any case, so a "green across every language"
//! badge is just this driver exiting 0.
//!
//! The driver is language-agnostic on purpose: it only speaks the conformance-resolve JSON protocol
//! (one resolution case in on stdin, `{"result": bool}` or `{"error": "Name"}` out on stdout).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
struct Registry {
    ports: Vec<Port>,
}

#[derive(Debug, Deserialize)]
struct Port {
    name: String,
    /// The executable to run, for example a built CLI binary or an interpreter.
    command: String,
    /// Arguments placed before the case is streamed on stdin, ending in the conformance-resolve
    /// subcommand, for example ["conformance-resolve"] or ["-m", "ftrio.cli", "conformance-resolve"].
    #[serde(default)]
    args: Vec<String>,
    /// Optional working directory for the command.
    #[serde(default)]
    cwd: Option<String>,
}

/// The driver lives at <repo>/driver, so the repo root is its parent.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("driver has a parent directory")
        .to_path_buf()
}

/// Feed one case to a port and return its outcome as a normalized string ("result:true",
/// "result:false", "error:DoesNotExist", ...) or an Err describing why the port could not answer.
fn ask_port(port: &Port, case_json: &str) -> Result<String, String> {
    let mut command = Command::new(&port.command);
    command.args(&port.args);
    if let Some(cwd) = &port.cwd {
        command.current_dir(cwd);
    }
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());

    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot spawn {}: {error}", port.command))?;
    child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(case_json.as_bytes())
        .map_err(|error| format!("cannot write stdin: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("cannot read output: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "exit {}: {}",
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("invalid JSON from port: {error} (got {:?})", stdout.trim()))?;
    normalize_outcome(&value)
}

fn normalize_outcome(value: &Value) -> Result<String, String> {
    if let Some(result) = value.get("result").and_then(|v| v.as_bool()) {
        return Ok(format!("result:{result}"));
    }
    if let Some(error) = value.get("error").and_then(|v| v.as_str()) {
        return Ok(format!("error:{error}"));
    }
    Err(format!("unrecognized outcome {value}"))
}

fn expected_outcome(expect: &Value) -> Option<String> {
    if let Some(result) = expect.get("result").and_then(|v| v.as_bool()) {
        return Some(format!("result:{result}"));
    }
    if let Some(error) = expect.get("error").and_then(|v| v.as_str()) {
        return Some(format!("error:{error}"));
    }
    None
}

fn main() {
    let root = repo_root();

    // Registry path: first CLI arg, else driver/ports.json.
    let registry_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("ports.json"));
    let registry_text = std::fs::read_to_string(&registry_path).unwrap_or_else(|error| {
        panic!("cannot read registry {}: {error}", registry_path.display())
    });
    let registry: Registry =
        serde_json::from_str(&registry_text).expect("ports.json is a valid registry");

    // Gather all resolution cases across files, preserving file grouping.
    let resolution_dir = root.join("fixtures/resolution");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&resolution_dir)
        .expect("read resolution dir")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().map(|ext| ext == "json").unwrap_or(false))
        .collect();
    files.sort();

    // matrix[port_index] = (passed, failed); plus a detailed failure list.
    let mut totals: Vec<(usize, usize)> = vec![(0, 0); registry.ports.len()];
    let mut failures: Vec<String> = Vec::new();

    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        let cases: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(file).expect("read fixture"))
                .expect("fixture is a JSON array");
        for case in &cases {
            let id = case.get("id").and_then(|v| v.as_str()).unwrap_or("<no id>");
            let expected = case
                .get("expect")
                .and_then(expected_outcome)
                .unwrap_or_else(|| "<malformed expect>".to_string());
            let case_json = serde_json::to_string(case).expect("serialize case");

            for (index, port) in registry.ports.iter().enumerate() {
                match ask_port(port, &case_json) {
                    Ok(actual) if actual == expected => totals[index].0 += 1,
                    Ok(actual) => {
                        totals[index].1 += 1;
                        failures.push(format!(
                            "  {port} {name}#{id}: expected {expected}, got {actual}",
                            port = port.name
                        ));
                    }
                    Err(reason) => {
                        totals[index].1 += 1;
                        failures.push(format!(
                            "  {port} {name}#{id}: {reason}",
                            port = port.name
                        ));
                    }
                }
            }
        }
    }

    // Print the matrix.
    println!("FtrIO cross-port conformance matrix\n");
    println!("{:<12} {:>8} {:>8} {:>8}", "port", "passed", "failed", "status");
    println!("{}", "-".repeat(40));
    let mut any_failed = false;
    for (index, port) in registry.ports.iter().enumerate() {
        let (passed, failed) = totals[index];
        if failed > 0 {
            any_failed = true;
        }
        println!(
            "{:<12} {:>8} {:>8} {:>8}",
            port.name,
            passed,
            failed,
            if failed == 0 { "PASS" } else { "FAIL" }
        );
    }

    if !failures.is_empty() {
        println!("\nfailures:");
        for failure in &failures {
            println!("{failure}");
        }
    }

    std::process::exit(if any_failed { 1 } else { 0 });
}
