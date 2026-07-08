# FtrIO resolution semantics

This is the precise, human-readable contract the fixtures encode, so the rules can be understood
without reverse-engineering the JSON. It is authoritative alongside the fixtures: if this document
and the fixtures ever disagree, that is a bug in one of them. Every rule here is exercised by at
least one fixture under `fixtures/`.

Only deterministic behaviour is pinned. Percentage rollout and A/B with no user roll a random number
and are out of scope except at their deterministic boundaries; see "Out of scope" at the end.

## The config wire contract

A config is the nested `appsettings.json` shape, with three sections, all optional:

```json
{
  "FtrIO":            { "BlueGreen": { "CurrentSlot": "blue", "KnownSlots": "blue,green" } },
  "Toggles":          { "SomeToggle": "true" },
  "TogglesOverrides": { "SomeToggle": { "alice": false } }
}
```

A fixture `config` of `null` means no config file exists at all. Each port parses a present config
exactly as it would a real file on disk.

### Value coercion

Values are read as strings before the strategy chain sees them, mirroring the .NET
`IConfiguration` indexer:

- A JSON boolean becomes `"true"` / `"false"` (lower case). Because every downstream comparison is
  case-insensitive, this matches the .NET runtime, which yields `"True"` / `"False"`.
- A JSON number becomes its text form (`1` becomes `"1"`, `85` becomes `"85"`).
- JSON `null` is treated as absent.

### Key access is case-insensitive

**Toggle keys are matched case-insensitively at every level of the config.** A lookup of
`newcheckout` resolves a config key `NewCheckout`; the same holds for the `FtrIO`, `Toggles`, and
`TogglesOverrides` section keys and for override user ids. This is a deliberate part of the contract,
not an accident of any one runtime: it must hold in every port. The .NET origin gets it for free
because `Microsoft.Extensions.Configuration` compares keys with `OrdinalIgnoreCase`; the Python and
Rust ports were originally case-sensitive here and were fixed to comply (see
[`docs/PORT_CONFORMANCE_GAPS.md`](docs/PORT_CONFORMANCE_GAPS.md), gap G-1). A port that matches keys
case-sensitively does not conform. (Fixture: `boolean.json#boolean_key_case_insensitive_match`.)

## Resolution order

To resolve a toggle key:

1. **No config file at all** (a `null` config): resolve **on**. This is the offline-safe default;
   nothing has been explicitly turned off, so everything runs. (Fixtures: `offline.json`.)
2. **A matching per-user override**: if there is a current user and `TogglesOverrides` has an entry
   for this toggle and that user, that value wins **unconditionally**, before any strategy runs.
   (Fixtures: `overrides.json`, `precedence.json`.)
3. **The strategy chain**: otherwise the toggle's raw value is offered to each strategy in order; the
   first whose `can_handle` accepts it decides the result via `should_execute`. `BooleanStrategy` is
   always appended last, so a plain boolean always resolves. (Fixtures: `precedence.json`.)

If the config is present but the key is absent from `Toggles`, resolution raises `DoesNotExist`. If a
value is present but no strategy can interpret it, resolution raises `ParsedOutOfRange`.

The conventional strategy order (the one the fixtures assume) is: percentage rollout, blue-green,
user targeting, attribute rules, A/B, then the boolean fallback.

## Overrides

- Consulted only when there is a context accessor **and** a current user id. With no user, overrides
  are ignored and evaluation falls through to the strategy chain. (Fixture:
  `overrides.json#override_ignored_when_no_user`.)
- Apply only to the named user; other users get the toggle's normal value. (Fixture:
  `override_ignored_for_nonmatching_user`.)
- Accept `true` / `false` / `1` / `0` as a JSON boolean, number, or string (`true`/`false` matched
  case-insensitively). (Fixtures: `override_accepts_number_one_as_true`,
  `override_accepts_number_zero_as_false`, `override_accepts_string_true`.)
- Are keyed `TogglesOverrides:<ToggleKey>:<UserId>` in the flattened config.

## The value grammar (the six strategies)

### Boolean (the fallback)

- Handles `true`, `false`, `1`, `0`. `true`/`false` are case-insensitive; `1`/`0` are exact.
- On for `true` (any case) and `1`; off for `false` (any case) and `0`.
- Always the last strategy, so a plain boolean resolves even when richer strategies did not claim the
  value. (Fixtures: `boolean.json`, `precedence.json`.)

### Percentage rollout

- Handles a value whose right-trimmed text ends with `%`.
- Deterministic only at the boundaries: `0%` is always **off**, `100%` is always **on**. Intermediate
  percentages roll per call and are not pinned. (Fixtures: `percentage.json`.)

### Blue-green

- Handles a value that names one of `FtrIO:BlueGreen:KnownSlots` (case-insensitive, trimmed).
- On when the value equals `FtrIO:BlueGreen:CurrentSlot` (case-insensitive); off for any other known
  slot. (Fixtures: `blue-green.json`.)

### User targeting

- Handles a value prefixed `users:` followed by a comma-separated user-id list.
- On when the current user id is in the list (case-insensitive, entries trimmed); off when the user is
  not listed; off when there is no current user. (Fixtures: `user-targeting.json`.)

### Attribute rules

- Handles a value prefixed `attribute:` of the form `attribute:<name> <operator> <expected>`, with the
  operator surrounded by single spaces.
- The named attribute is read from the context; comparisons are case-insensitive on the values.
- Operators (each with a matching and a non-matching fixture in `attribute-rules.json`):
  - `equals` / `notEquals`: value equals / does not equal expected.
  - `startsWith` / `endsWith`: value starts / ends with expected.
  - `contains`: value contains expected.
  - `in` / `notIn`: value is / is not one of the comma-separated expected list.

### A/B testing

- Handles `ab:<percentage>` or `ab:<percentage>:<salt>`.
- With a current user the decision is deterministic: `computeBucket(userId, toggleKey, salt) < percentage`.
  With no user it rolls per call and is out of scope. (Fixtures: `ab.json`, using the pinned buckets.)

## The A/B bucketing algorithm

`computeBucket(userId, toggleKey, salt)`:

1. Build the input `userId:toggleKey` when the salt is empty, else `userId:toggleKey:salt`.
2. Take the SHA-256 digest of the UTF-8 bytes.
3. Read the first four digest bytes as a **little-endian signed 32-bit integer**.
4. Take its absolute value **modulo 100**.

The pinned vectors live in `fixtures/bucket/ab-vectors.json`. For example `alice`+`TestingABTest`
(unsalted) is bucket 84, so `ab:85` is on and `ab:80` is off for alice; `alice`+`TestingABTestSalted`
with salt `round2` is bucket 2, so `ab:50:round2` is on.

**Documented edge case:** for the roughly one-in-four-billion input whose first four hash bytes equal
the minimum signed 32-bit value, the absolute value is `2147483648` before the modulo (the Python and
Rust behaviour, which the contract pins). .NET throws on that single input; none of the pinned vectors
reach it.

## Canonical errors

Each port maps these to its own error type:

- `DoesNotExist`: the key is absent from `Toggles` (config present). (Fixtures: `errors.json`.)
- `ParsedOutOfRange`: the value exists but no strategy can interpret it, e.g. `"ASDF"`. (Fixtures:
  `errors.json`.)
- `AttributeMissing`: reserved. It concerns a *method* gated without a resolvable toggle key (the
  per-port decorator / attribute API), not a missing context attribute, and is out of scope for these
  fixtures.

## Out of scope

Not pinned, because they cannot or should not be matched cross-language: percentage rollout and A/B
with no user (random RNG); reload-on-change and file watching; the provider pipeline and buffer; and
CLI source scanning and manifest generation. Each is a port's own concern, tested per port.
