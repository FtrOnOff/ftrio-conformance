# Adopting the conformance suite

A new port passing this suite is the definition of "faithful". This guide shows how any port wires it
in: as a pinned git submodule plus one native test that runs every fixture through the port's real
resolver, gated in CI. The reference runners in `reference/` are the fully worked examples; the
snippets below are the same pattern in each port's own idiom.

There are two layers:

1. **Per-port native test** (required): each port vendors the suite and runs it in its own test
   framework. This is what gates each port's CI and delivers the drift protection.
2. **Cross-port matrix** (Phase 6, optional but built): each port's CLI exposes a hidden
   `conformance-resolve` subcommand, and the language-agnostic driver in `driver/` runs every port
   against every fixture to produce a compatibility matrix.

## 1. Vendor the suite as a pinned submodule

Add this repository at a stable path, pinned to a released tag (never a moving branch, so the contract
cannot change under the port without a deliberate bump):

```
git submodule add https://github.com/FtrOnOff/ftrio-conformance tests/conformance
cd tests/conformance && git checkout v0.1.0 && cd -
git add .gitmodules tests/conformance
git commit -m "Vendor ftrio-conformance v0.1.0"
```

CI must checkout submodules (`actions/checkout@v4` with `submodules: true`). To adopt a new contract
version later, `git -C tests/conformance checkout vX.Y.Z` and commit; the changelog says what changed.

## 2. The native conformance test

The shape is identical in every language:

- Glob `tests/conformance/fixtures/resolution/*.json`; each file is an array of resolution cases.
- For each case: materialise `config` as the port would read it (write it to a temp `appsettings.json`,
  or feed it through the port's config path), build the port's full resolver with a context accessor
  from `context`, resolve `toggleKey`, and assert the `expect.result` boolean or that the resolution
  raised the error mapped from `expect.error`.
- Iterate `tests/conformance/fixtures/bucket/ab-vectors.json` through the port's bucket function and
  assert the expected bucket.

Validating each fixture against `schema/` in the test is optional (the suite already validates them);
the load-bearing part is running them through the real resolver.

### Rust (`tests/conformance.rs`)

This mirrors `reference/rust/src/main.rs`, which is verified passing. As an integration test it reads
fixtures from the submodule and drives the real chain:

```rust
use std::sync::Arc;
use std::collections::HashMap;
use ftrio::{FtrIoContextAccessor, ToggleError, ToggleParser, ToggleParserBuilder};
use serde_json::Value;

struct Ctx { user: Option<String>, attrs: HashMap<String, String> }
impl FtrIoContextAccessor for Ctx {
    fn get_user_id(&self) -> Option<String> { self.user.clone() }
    fn get_attribute(&self, name: &str) -> Option<String> { self.attrs.get(name).cloned() }
}

fn outcome(case: &Value) -> String {
    let config = case.get("config").cloned().unwrap_or(Value::Null);
    let dir = std::env::temp_dir().join(format!("ftrio_conf_{}", rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("appsettings.json");
    let (slot, slots) = if config.is_null() { (None, vec![]) } else {
        std::fs::write(&app, serde_json::to_string(&config).unwrap()).unwrap();
        blue_green(&config)
    };
    let ctx = context_from(case);
    let parser = ToggleParserBuilder::new()
        .with_base_path(&app)
        .with_percentage_rollout()
        .with_blue_green(slot, slots)
        .with_context_strategies()
        .with_context_accessor(Arc::new(ctx))
        .with_overrides()
        .build().unwrap();
    match parser.get_toggle_status(case["toggleKey"].as_str().unwrap()) {
        Ok(b) => format!("result:{b}"),
        Err(ToggleError::DoesNotExist { .. }) => "error:DoesNotExist".into(),
        Err(ToggleError::ParsedOutOfRange { .. }) => "error:ParsedOutOfRange".into(),
        Err(ToggleError::AttributeMissing { .. }) => "error:AttributeMissing".into(),
    }
}

#[test]
fn conformance() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/conformance/fixtures/resolution");
    // ... glob dir, parse each file as Vec<Value>, compare outcome(&case) to the expect block ...
}
```

`compute_bucket` is public, so the bucket vectors are a direct loop:
`assert_eq!(ftrio::compute_bucket(u, k, salt), expected)`.

### Python (`tests/conformance/test_conformance.py`)

Uses `ToggleParserBuilder`. The port's blue-green and file source read `appsettings.json` from the
current working directory, so the test `chdir`s into a temp dir per case (see
`reference/python/run.py`, the verified worked example):

```python
import json, os, tempfile, pytest
from pathlib import Path
from ftrio import ToggleParserBuilder, compute_bucket
from ftrio.context import FtrIOContextAccessor
from ftrio.exceptions import (ToggleDoesNotExistError, ToggleParsedOutOfRangeError,
                              ToggleAttributeMissingError)

ROOT = Path(__file__).parent / "fixtures"

class Ctx(FtrIOContextAccessor):
    def __init__(self, uid, attrs): self._uid, self._attrs = uid, attrs or {}
    def get_user_id(self): return self._uid
    def get_attribute(self, name): return self._attrs.get(name)

def outcome(case):
    ctx = Ctx((case.get("context") or {}).get("userId"),
              (case.get("context") or {}).get("attributes"))
    cwd = os.getcwd()
    with tempfile.TemporaryDirectory() as d:
        if case["config"] is not None:
            (Path(d) / "appsettings.json").write_text(json.dumps(case["config"]))
        os.chdir(d)
        try:
            parser = (ToggleParserBuilder().with_percentage_rollout().with_blue_green()
                      .with_context_strategies(ctx).with_overrides().build())
            try:
                return ("result", parser.get_toggle_status(case["toggleKey"]))
            except (ToggleDoesNotExistError, ToggleParsedOutOfRangeError,
                    ToggleAttributeMissingError) as e:
                return ("error", {ToggleDoesNotExistError: "DoesNotExist",
                                  ToggleParsedOutOfRangeError: "ParsedOutOfRange",
                                  ToggleAttributeMissingError: "AttributeMissing"}[type(e)])
        finally:
            os.chdir(cwd)

@pytest.mark.parametrize("case", [c for f in sorted((ROOT/"resolution").glob("*.json"))
                                    for c in json.loads(f.read_text())])
def test_resolution(case):
    kind, value = outcome(case)
    if "result" in case["expect"]:
        assert kind == "result" and value == case["expect"]["result"]
    else:
        assert kind == "error" and value == case["expect"]["error"]

@pytest.mark.parametrize("v", json.loads((ROOT/"bucket/ab-vectors.json").read_text()))
def test_bucket(v):
    assert compute_bucket(v["userId"], v["toggleKey"], v["salt"]) == v["expect"]["bucket"]
```

### .NET (`FtrIOTests/ConformanceTests.cs`)

Builds the same chain with the .NET constructors and a context-accessor test double. `GetToggleStatus`
throws, so error cases assert the thrown type:

```csharp
private sealed class FixtureAccessor : IFtrIOContextAccessor {
    private readonly string? _userId; private readonly Dictionary<string,string> _attrs;
    public FixtureAccessor(string? userId, Dictionary<string,string> attrs){ _userId=userId; _attrs=attrs; }
    public string? GetUserId() => _userId;
    public string? GetAttribute(string name) => _attrs.TryGetValue(name, out var v) ? v : null;
}

private static bool Resolve(JsonNode @case, out string? error) {
    error = null;
    var dir = Directory.CreateTempSubdirectory().FullName;
    if (@case["config"] is JsonNode config)
        File.WriteAllText(Path.Combine(dir, "appsettings.json"), config.ToJsonString());
    var ctx = /* build FixtureAccessor from @case["context"] */;
    var parser = new StrategyToggleParser(ctx, dir,
        new PercentageRolloutStrategy(), new BlueGreenStrategy(dir),
        new UserTargetingStrategy(ctx), new AttributeRuleStrategy(ctx), new ABTestStrategy(ctx));
    try { return parser.GetToggleStatus((string)@case["toggleKey"]!); }
    catch (ToggleDoesNotExistException) { error = "DoesNotExist"; return false; }
    catch (ToggleParsedOutOfRangeException) { error = "ParsedOutOfRange"; return false; }
}
// A [TestCaseSource] enumerates the fixture files and asserts result/error per case; a second source
// iterates ab-vectors.json through the ports A/B bucket function.
```

## 3. CI gating

Add a step that checks out submodules and runs the conformance test. GitHub Actions, per port:

```yaml
- uses: actions/checkout@v4
  with: { submodules: true }
# Rust:   - run: cargo test --test conformance
# Python: - run: pip install -e . jsonschema && pytest tests/conformance
# .NET:   - run: dotnet test --filter FullyQualifiedName~ConformanceTests
```

A drift now fails the build. That is the whole point.

## 4. Cross-port matrix (Phase 6)

Each port's CLI grows a hidden `conformance-resolve` subcommand: read one resolution case as JSON on
stdin, print `{"result": true}` / `{"result": false}` or `{"error": "DoesNotExist"}` on stdout. The
full protocol and the driver's usage are in [`driver/README.md`](../driver/README.md).

Two ports implement it today and are driven green (51/51 resolution cases each):

- **Rust** (`ftrio conformance-resolve`): apply
  [`port-fixes/ftrio-rust-conformance-resolve-subcommand.patch`](port-fixes/ftrio-rust-conformance-resolve-subcommand.patch).
  It adds `ftrio` as a workspace dependency of `ftrio-cli`, a hidden `ConformanceResolve` subcommand,
  and `ftrio-cli/src/conformance.rs` (the resolve logic).
- **Python** (`python -m ftrio.cli conformance-resolve`): apply
  [`port-fixes/ftrio-python-conformance-resolve-subcommand.patch`](port-fixes/ftrio-python-conformance-resolve-subcommand.patch).
  It adds a hidden `conformance-resolve` subparser and a `_conformance_resolve()` handler to
  `ftrio/cli.py`.
- **.NET** (the CLI project): add a hidden verb that reads `Console.In`, resolves through the same
  `StrategyToggleParser` chain the native test builds, and writes `{"result": ...}` / `{"error": ...}`
  to `Console.Out`. (Not yet implemented; follows the same shape.)

Register each port in [`driver/ports.json`](../driver/ports.json) and run the driver:

```json
{
  "ports": [
    { "name": "rust",   "command": "ftrio",  "args": ["conformance-resolve"] },
    { "name": "python", "command": "python", "args": ["-m", "ftrio.cli", "conformance-resolve"] },
    { "name": "dotnet", "command": "dotnet", "args": ["run", "--project", "FtrIO.Cli", "--", "conformance-resolve"] }
  ]
}
```

`command` must resolve to that port's built CLI (an absolute path, or a name on `PATH`); on Windows,
if the `python` name is shadowed by the Microsoft Store shim, use the `py` launcher or the full
interpreter path. See [`driver/README.md`](../driver/README.md) for the concrete values used in the
verified run.

```
cd driver && cargo run              # prints the matrix, exits non-zero if any port fails any case
```

Example output for the two shipped ports:

```
port           passed   failed   status
----------------------------------------
rust               51        0     PASS
python             51        0     PASS
```

The driver is language-agnostic: it only speaks the stdin/stdout JSON protocol, so a BASIC or
bare-metal port joins the matrix the moment its CLI can answer `conformance-resolve`.

## Definition of done for a new port

1. Submodule pinned to a released tag.
2. Native conformance test green (resolution + bucket).
3. Test gated in CI with submodules checked out.
4. (Optional) `conformance-resolve` implemented and the port added to `driver/ports.json`.
