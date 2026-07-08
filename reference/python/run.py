#!/usr/bin/env python3
"""FtrIO conformance reference runner (Python).

The Python counterpart of reference/rust: it loads every fixture, validates it against its JSON
Schema, then runs each case through the real FtrIO Python port's resolution logic and asserts the
expected outcome. A disagreement is a signal, never something to paper over; the runner reports every
failure and exits non-zero so CI can gate on it.

Requirements:
  * The ``ftrio`` package must be importable (install the port, or add the ftrio-python checkout /
    submodule to PYTHONPATH).
  * The ``jsonschema`` package must be installed (``pip install jsonschema``).

Run from anywhere:
  python reference/python/run.py
"""

from __future__ import annotations

import json
import os
import sys
import tempfile
from pathlib import Path

# The repository root is two levels up from this script (reference/python -> repo root).
REPO_ROOT = Path(__file__).resolve().parents[2]

try:
    from jsonschema import Draft202012Validator
except ImportError:  # pragma: no cover - environment guard
    print("error: this runner needs the 'jsonschema' package (pip install jsonschema)", file=sys.stderr)
    raise

try:
    from ftrio import ToggleParserBuilder, compute_bucket
    from ftrio.exceptions import ToggleDoesNotExistError, ToggleParsedOutOfRangeError
    from ftrio.exceptions import ToggleAttributeMissingError
    from ftrio.context import FtrIOContextAccessor
except ImportError:  # pragma: no cover - environment guard
    print(
        "error: the 'ftrio' package must be importable. Install the port or add the "
        "ftrio-python checkout to PYTHONPATH.",
        file=sys.stderr,
    )
    raise


class FixtureContextAccessor(FtrIOContextAccessor):
    """A context accessor backed by a fixture's context block."""

    def __init__(self, user_id, attributes):
        self._user_id = user_id
        self._attributes = attributes or {}

    def get_user_id(self):
        return self._user_id

    def get_attribute(self, attribute_name):
        return self._attributes.get(attribute_name)


def _canonical_error_name(exception) -> str:
    """Map a port exception to the fixture's canonical error name."""
    if isinstance(exception, ToggleDoesNotExistError):
        return "DoesNotExist"
    if isinstance(exception, ToggleParsedOutOfRangeError):
        return "ParsedOutOfRange"
    if isinstance(exception, ToggleAttributeMissingError):
        return "AttributeMissing"
    # Any other exception is a genuine failure, surfaced as its class name.
    return type(exception).__name__


def resolve(case):
    """Run one resolution case through the port, returning ("result", bool) or ("error", name)."""
    config = case["config"]
    context = case.get("context")
    accessor = FixtureContextAccessor(
        context.get("userId") if context else None,
        context.get("attributes") if context else {},
    )

    # Each case runs in its own temp directory. The port's blue-green strategy and file source both
    # read appsettings.json from the current working directory, so we chdir into it (exactly how a
    # real application resolves its config) and restore afterwards.
    previous_cwd = os.getcwd()
    with tempfile.TemporaryDirectory(prefix="ftrio_conf_") as directory:
        if config is not None:
            (Path(directory) / "appsettings.json").write_text(
                json.dumps(config, indent=2), encoding="utf-8"
            )
        os.chdir(directory)
        try:
            parser = (
                ToggleParserBuilder()
                .with_percentage_rollout()
                .with_blue_green()
                .with_context_strategies(accessor)
                .with_overrides()
                .build()
            )
            try:
                return ("result", parser.get_toggle_status(case["toggleKey"]))
            except (
                ToggleDoesNotExistError,
                ToggleParsedOutOfRangeError,
                ToggleAttributeMissingError,
            ) as error:
                return ("error", _canonical_error_name(error))
        finally:
            os.chdir(previous_cwd)


def check_resolution(case) -> str | None:
    """Return an error message on mismatch, or None when the case passes."""
    kind, value = resolve(case)
    expect = case["expect"]
    if "result" in expect:
        if kind == "result" and value == expect["result"]:
            return None
        got = value if kind == "result" else f"error {value}"
        return f"expected result {expect['result']}, got {got}"
    if "error" in expect:
        if kind == "error" and value == expect["error"]:
            return None
        got = f"error {value}" if kind == "error" else f"result {value}"
        return f"expected error {expect['error']}, got {got}"
    return "malformed expect block"


def _load_validator(schema_path: Path) -> Draft202012Validator:
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    return Draft202012Validator(schema)


def _schema_errors(validator: Draft202012Validator, instance) -> list[str]:
    return [f"{error.message} at /{'/'.join(str(p) for p in error.path)}" for error in validator.iter_errors(instance)]


def main() -> int:
    resolution_validator = _load_validator(REPO_ROOT / "schema" / "resolution-case.schema.json")
    bucket_validator = _load_validator(REPO_ROOT / "schema" / "bucket-case.schema.json")

    passed = 0
    failed = 0

    def fail(context: str, message: str):
        nonlocal failed
        failed += 1
        print(f"  FAIL  {context}: {message}")

    resolution_dir = REPO_ROOT / "fixtures" / "resolution"
    for file in sorted(resolution_dir.glob("*.json")):
        print(f"resolution/{file.name}")
        cases = json.loads(file.read_text(encoding="utf-8"))
        for case in cases:
            case_id = case.get("id", "<no id>")
            schema_errors = _schema_errors(resolution_validator, case)
            if schema_errors:
                fail(f"{file.name}#{case_id}", "schema: " + "; ".join(schema_errors))
                continue
            message = check_resolution(case)
            if message is None:
                passed += 1
            else:
                fail(f"{file.name}#{case_id}", message)

    bucket_file = REPO_ROOT / "fixtures" / "bucket" / "ab-vectors.json"
    print("bucket/ab-vectors.json")
    for case in json.loads(bucket_file.read_text(encoding="utf-8")):
        case_id = case.get("id", "<no id>")
        schema_errors = _schema_errors(bucket_validator, case)
        if schema_errors:
            fail(f"ab-vectors#{case_id}", "schema: " + "; ".join(schema_errors))
            continue
        actual = compute_bucket(case["userId"], case["toggleKey"], case["salt"])
        if actual == case["expect"]["bucket"]:
            passed += 1
        else:
            fail(f"ab-vectors#{case_id}", f"expected bucket {case['expect']['bucket']}, got {actual}")

    print(f"\n{passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
