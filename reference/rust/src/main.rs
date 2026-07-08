//! FtrIO conformance reference runner (Rust).
//!
//! This is the Phase 4 reference: it loads every fixture, validates it against its JSON Schema, then
//! runs each case through the real FtrIO Rust port's resolution logic and asserts the expected
//! outcome. If a fixture disagrees with the port, that disagreement is a signal: either the fixture
//! is wrong or the port has a bug. The runner never papers over a mismatch; it reports every failure
//! and exits non-zero so CI can gate on it.
//!
//! It doubles as the worked example other ports copy: the shape of "glob fixtures, feed config +
//! context + toggleKey through the resolver, compare" is identical in every language.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ftrio::{
    FtrIoContextAccessor, ToggleError, ToggleParser, ToggleParserBuilder,
};
use jsonschema::JSONSchema;
use serde::Deserialize;
use serde_json::Value;

/// The repository root, derived from this crate's location (reference/rust -> ../..).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

// ── Fixture shapes ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ResolutionCase {
    // Present for symmetry with the fixture shape; the runner reads the id from the raw JSON for
    // reporting before deserializing, so the struct field itself is not read.
    #[allow(dead_code)]
    id: String,
    // A JSON object for a present config, or null (deserialized to None) for "no config file".
    config: Option<Value>,
    #[serde(default)]
    context: Option<FixtureContext>,
    #[serde(rename = "toggleKey")]
    toggle_key: String,
    expect: Expect,
}

#[derive(Debug, Deserialize, Clone)]
struct FixtureContext {
    #[serde(rename = "userId")]
    user_id: Option<String>,
    #[serde(default)]
    attributes: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct Expect {
    result: Option<bool>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BucketCase {
    id: String,
    #[serde(rename = "userId")]
    user_id: String,
    #[serde(rename = "toggleKey")]
    toggle_key: String,
    salt: String,
    expect: BucketExpect,
}

#[derive(Debug, Deserialize)]
struct BucketExpect {
    bucket: u32,
}

// ── Context accessor backed by a fixture's context ─────────────────────────────

struct FixtureContextAccessor {
    user_id: Option<String>,
    attributes: HashMap<String, String>,
}

impl FtrIoContextAccessor for FixtureContextAccessor {
    fn get_user_id(&self) -> Option<String> {
        self.user_id.clone()
    }
    fn get_attribute(&self, attribute_name: &str) -> Option<String> {
        self.attributes.get(attribute_name).cloned()
    }
}

// ── Resolution: drive a case through the port's real resolver ──────────────────

static CASE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The outcome of resolving a case, in the fixture's own vocabulary.
enum Outcome {
    Result(bool),
    Error(String),
}

/// Read FtrIO:BlueGreen:CurrentSlot and KnownSlots out of a fixture config, exactly as the port's
/// own default chain reads them, so the blue-green strategy is wired the same way.
fn parse_blue_green(config: &Option<Value>) -> (Option<String>, Vec<String>) {
    let config = match config {
        Some(value) => value,
        None => return (None, Vec::new()),
    };
    let blue_green = config.get("FtrIO").and_then(|ftrio| ftrio.get("BlueGreen"));
    let current_slot = blue_green
        .and_then(|section| section.get("CurrentSlot"))
        .and_then(|value| value.as_str())
        .map(|slot| slot.to_string());
    let known_slots = blue_green
        .and_then(|section| section.get("KnownSlots"))
        .and_then(|value| value.as_str())
        .map(|slots| {
            slots
                .split(',')
                .map(str::trim)
                .filter(|slot| !slot.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    (current_slot, known_slots)
}

fn resolve(case: &ResolutionCase) -> Result<Outcome, String> {
    // Each case gets its own temp directory so a written appsettings.json cannot leak between cases.
    let unique = CASE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!("ftrio_conf_{}_{}", process::id(), unique));
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let app_settings_path = directory.join("appsettings.json");

    // A present config is written to disk so the port parses it exactly as it would a real file
    // (this exercises the port's own JSON coercion). A null config leaves no file, which the port
    // reads as the offline default.
    if let Some(config) = &case.config {
        let serialized = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
        std::fs::write(&app_settings_path, serialized).map_err(|error| error.to_string())?;
    }

    let (current_slot, known_slots) = parse_blue_green(&case.config);

    let accessor = FixtureContextAccessor {
        user_id: case.context.as_ref().and_then(|context| context.user_id.clone()),
        attributes: case
            .context
            .as_ref()
            .map(|context| context.attributes.clone())
            .unwrap_or_default(),
    };

    // Assemble the port's conventional full chain (percentage, blue-green, user targeting, attribute
    // rules, A/B; boolean is appended last by the parser), context-aware and with overrides enabled.
    let parser = ToggleParserBuilder::new()
        .with_base_path(&app_settings_path)
        .with_percentage_rollout()
        .with_blue_green(current_slot, known_slots)
        .with_context_strategies()
        .with_context_accessor(Arc::new(accessor))
        .with_overrides()
        .build()
        .map_err(|error| error.to_string())?;

    match parser.get_toggle_status(&case.toggle_key) {
        Ok(status) => Ok(Outcome::Result(status)),
        Err(ToggleError::DoesNotExist { .. }) => Ok(Outcome::Error("DoesNotExist".to_string())),
        Err(ToggleError::ParsedOutOfRange { .. }) => {
            Ok(Outcome::Error("ParsedOutOfRange".to_string()))
        }
        Err(ToggleError::AttributeMissing { .. }) => {
            Ok(Outcome::Error("AttributeMissing".to_string()))
        }
    }
}

/// Compare a resolved outcome against the fixture's expectation, returning an error string on
/// mismatch.
fn check_resolution(case: &ResolutionCase) -> Result<(), String> {
    let outcome = resolve(case)?;
    match (&case.expect.result, &case.expect.error, outcome) {
        (Some(expected), None, Outcome::Result(actual)) => {
            if *expected == actual {
                Ok(())
            } else {
                Err(format!("expected result {expected}, got {actual}"))
            }
        }
        (None, Some(expected), Outcome::Error(actual)) => {
            if *expected == actual {
                Ok(())
            } else {
                Err(format!("expected error {expected}, got {actual}"))
            }
        }
        (Some(expected), None, Outcome::Error(actual)) => {
            Err(format!("expected result {expected}, got error {actual}"))
        }
        (None, Some(expected), Outcome::Result(actual)) => {
            Err(format!("expected error {expected}, got result {actual}"))
        }
        _ => Err("malformed expect block".to_string()),
    }
}

// ── JSON Schema loading ────────────────────────────────────────────────────────

fn compile_schema(path: &Path) -> JSONSchema {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read schema {}: {error}", path.display()));
    let schema: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("cannot parse schema {}: {error}", path.display()));
    // Leak the schema Value so the compiled JSONSchema can borrow it for 'static; the runner is a
    // short-lived process, so this one-time leak is harmless and keeps the call sites simple.
    let schema: &'static Value = Box::leak(Box::new(schema));
    JSONSchema::compile(schema)
        .unwrap_or_else(|error| panic!("invalid schema {}: {error}", path.display()))
}

fn validation_errors(schema: &JSONSchema, instance: &Value) -> Vec<String> {
    match schema.validate(instance) {
        Ok(()) => Vec::new(),
        Err(errors) => errors
            .map(|error| format!("{} at {}", error, error.instance_path))
            .collect(),
    }
}

// ── Reporting ──────────────────────────────────────────────────────────────────

#[derive(Default)]
struct Tally {
    passed: usize,
    failed: usize,
}

impl Tally {
    fn pass(&mut self) {
        self.passed += 1;
    }
    fn fail(&mut self, context: &str, message: &str) {
        self.failed += 1;
        println!("  FAIL  {context}: {message}");
    }
}

fn main() {
    let root = repo_root();
    let resolution_schema = compile_schema(&root.join("schema/resolution-case.schema.json"));
    let bucket_schema = compile_schema(&root.join("schema/bucket-case.schema.json"));

    let mut tally = Tally::default();

    // Resolution fixtures: every *.json under fixtures/resolution.
    let resolution_dir = root.join("fixtures/resolution");
    let mut resolution_files: Vec<PathBuf> = std::fs::read_dir(&resolution_dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", resolution_dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().map(|ext| ext == "json").unwrap_or(false))
        .collect();
    resolution_files.sort();

    for file in &resolution_files {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        println!("resolution/{name}");
        let text = std::fs::read_to_string(file).expect("read fixture");
        let array: Vec<Value> = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("fixture {name} is not a JSON array: {error}"));

        for value in &array {
            let id = value
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("<no id>")
                .to_string();

            // Schema validation first: a malformed fixture is a suite bug.
            let schema_errors = validation_errors(&resolution_schema, value);
            if !schema_errors.is_empty() {
                tally.fail(&format!("{name}#{id}"), &format!("schema: {}", schema_errors.join("; ")));
                continue;
            }

            let case: ResolutionCase = match serde_json::from_value(value.clone()) {
                Ok(case) => case,
                Err(error) => {
                    tally.fail(&format!("{name}#{id}"), &format!("deserialize: {error}"));
                    continue;
                }
            };

            match check_resolution(&case) {
                Ok(()) => tally.pass(),
                Err(message) => tally.fail(&format!("{name}#{id}"), &message),
            }
        }
    }

    // Bucket fixtures: the pinned A/B determinism vectors, run through the port's compute_bucket.
    let bucket_file = root.join("fixtures/bucket/ab-vectors.json");
    println!("bucket/ab-vectors.json");
    let text = std::fs::read_to_string(&bucket_file).expect("read bucket fixture");
    let array: Vec<Value> = serde_json::from_str(&text).expect("bucket fixture is a JSON array");
    for value in &array {
        let id = value
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("<no id>")
            .to_string();
        let schema_errors = validation_errors(&bucket_schema, value);
        if !schema_errors.is_empty() {
            tally.fail(&format!("ab-vectors#{id}"), &format!("schema: {}", schema_errors.join("; ")));
            continue;
        }
        let case: BucketCase = match serde_json::from_value(value.clone()) {
            Ok(case) => case,
            Err(error) => {
                tally.fail(&format!("ab-vectors#{id}"), &format!("deserialize: {error}"));
                continue;
            }
        };
        let actual = ftrio::compute_bucket(&case.user_id, &case.toggle_key, &case.salt);
        if actual == case.expect.bucket {
            tally.pass();
        } else {
            tally.fail(
                &format!("ab-vectors#{}", case.id),
                &format!("expected bucket {}, got {}", case.expect.bucket, actual),
            );
        }
    }

    println!(
        "\n{} passed, {} failed",
        tally.passed, tally.failed
    );
    if tally.failed > 0 {
        process::exit(1);
    }
}
