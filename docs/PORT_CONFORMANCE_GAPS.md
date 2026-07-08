# Port conformance gaps (filed bugs)

When a port disagrees with the fixtures, the fixtures are the source of truth (principle 1): either
the fixture is wrong, or the port has a bug. This document records the gaps found while validating
the suite against the shipped ports, and the fix each port needs to conform. Each gap is tied to the
fixture that exercises it, so re-running the conformance suite is the acceptance test for the fix.

## G-1. Case-insensitive toggle-key matching

**Decision:** case-insensitive key matching is part of the cross-language contract (author decision on
open question O-1 in `BEHAVIOUR_CATALOGUE.md`). The fixture
`fixtures/resolution/boolean.json#boolean_key_case_insensitive_match` pins it: a lookup of
`newcheckout` must resolve a config key `NewCheckout`.

**Root cause.** The .NET origin gets this for free: `Microsoft.Extensions.Configuration` compares keys
with `ConfigurationKeyComparer`, which is `OrdinalIgnoreCase`. The Python and Rust ports reimplemented
config access over a plain map with exact-match lookup, so they were case-sensitive on keys and failed
the fixture (verified: the Rust port returned `DoesNotExist` for `newcheckout`).

**Status per port:**

| Port | Before | Fix |
|---|---|---|
| .NET | Conforms (IConfiguration is `OrdinalIgnoreCase`) | none needed |
| Python | Case-sensitive `AppSettingsConfiguration.get_value` | `port-fixes/ftrio-python-case-insensitive-keys.patch` |
| Rust | Case-sensitive `config::navigate` | `port-fixes/ftrio-rust-case-insensitive-keys.patch` |

**The fix (both ports).** Match the colon-delimited key case-insensitively, preferring an exact match
first as a fast path and falling back to a case-insensitive scan, so the whole flattened view behaves
like `IConfiguration`. The patches in `port-fixes/` apply against the mined commits
(`ftrio-python` `1c04c1c`, `ftrio-rust` `79b0b44`). Apply with, for example:

```
cd ftrio-rust && git apply /path/to/ftrio-conformance/docs/port-fixes/ftrio-rust-case-insensitive-keys.patch
cd ftrio-python && git apply /path/to/ftrio-conformance/docs/port-fixes/ftrio-python-case-insensitive-keys.patch
```

The Rust fix was applied and verified locally: the port's own test suite still passes, and the Rust
reference runner then passes all fixtures (57 passed, 0 failed). The Python fix is the direct analogue;
run `reference/python/run.py` after applying it to confirm.

These should be raised as issues / pull requests against `FtrOnOff/ftrio-python` and
`FtrOnOff/ftrio-rust`, and the ports should vendor a suite version that includes the fixture (Phase 5)
so the behaviour cannot silently regress again.

## Divergences intentionally not encoded

`BEHAVIOUR_CATALOGUE.md` open questions O-2 through O-7 record smaller behavioural differences (A/B and
percentage out-of-range handling, `ab:` prefix casing, missing-attribute handling, boolean whitespace).
None are pinned by fixtures today; the fixtures are constructed to stay inside the agreed behaviour.
They are listed so the author can decide later whether to reconcile them in the ports and then extend
the contract.
