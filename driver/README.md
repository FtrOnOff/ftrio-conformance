# Cross-port conformance matrix driver

A language-agnostic driver that runs every resolution fixture against every registered port and prints
a compatibility matrix. It knows nothing about any port's internals; it only speaks the
`conformance-resolve` protocol, so a BASIC or bare-metal port joins the matrix the moment its CLI can
answer.

## The `conformance-resolve` protocol

Each port's CLI exposes a hidden `conformance-resolve` subcommand:

- **stdin**: one resolution case as JSON (the same shape as a `fixtures/resolution/*.json` element;
  the `expect` block is ignored).
- **stdout**: the outcome as JSON, either `{"result": true}` / `{"result": false}` for a decision, or
  `{"error": "DoesNotExist"}` / `{"error": "ParsedOutOfRange"}` / `{"error": "AttributeMissing"}` for a
  named error.
- **exit 0** on a produced outcome; non-zero only for a harness failure (bad stdin, etc.).

Reference implementations that ship today:

- **Rust** (`ftrio conformance-resolve`): patch `docs/port-fixes/ftrio-rust-conformance-resolve-subcommand.patch`.
- **Python** (`python -m ftrio.cli conformance-resolve`): patch `docs/port-fixes/ftrio-python-conformance-resolve-subcommand.patch`.

## The registry: `ports.json`

```json
{
  "ports": [
    { "name": "rust",   "command": "ftrio",  "args": ["conformance-resolve"] },
    { "name": "python", "command": "python", "args": ["-m", "ftrio.cli", "conformance-resolve"] }
  ]
}
```

Each port is `{ name, command, args, cwd? }`. `command` + `args` must invoke that port's
`conformance-resolve`; the driver streams each case to stdin and reads the outcome from stdout. `cwd`
is optional. The commands above assume the Rust CLI is on `PATH` and the `ftrio` Python package is
importable; adjust `command` to an absolute path (or an interpreter path) for your checkout.

## Running

```
cargo run                       # uses ./ports.json
cargo run -- path/to/ports.json # custom registry
```

It prints one row per port (passed / failed / status) plus every mismatch, and exits non-zero if any
port fails any case, so "green across every language" is just this driver exiting 0.

## Reproducing the verified two-language run

Both shipped ports were driven green (51/51 resolution cases each) in the authoring environment with
the following concrete registry. Adjust the paths to your checkouts:

```json
{
  "ports": [
    { "name": "rust",   "command": "<ftrio-rust>/target/debug/ftrio.exe", "args": ["conformance-resolve"] },
    { "name": "python", "command": "<python>/python.exe", "args": ["-m", "ftrio.cli", "conformance-resolve"] }
  ]
}
```

Build/prepare each port first:

- Rust: `cargo build -p ftrio-cli` in the ftrio-rust checkout (the binary lands in `target/debug/`).
- Python: `pip install -e .` in the ftrio-python checkout so `ftrio` is importable. On Windows, if the
  `python` name is shadowed by the Microsoft Store shim, use the `py` launcher or the full interpreter
  path in `command`.

The bucket vectors (`fixtures/bucket/ab-vectors.json`) are not part of the resolve protocol; they are
covered by each port's native conformance test and by the reference runners, which call the port's
`compute_bucket` directly.
