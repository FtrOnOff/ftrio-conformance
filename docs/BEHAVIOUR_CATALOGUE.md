# FtrIO Behaviour Catalogue (Phase 1)

This document is the Phase 1 deliverable of the FtrIO Conformance Suite: a written catalogue of the
exact, deterministic behaviours the fixtures must encode, mined from the three shipped ports. It is
not the fixtures themselves; it is the evidence and the reasoning that the fixtures will be built
from, plus a list of open questions where the ports do not currently agree.

The guiding principle is faithfulness to actual current behaviour, not aspiration: every behaviour
below is what the ports genuinely do today, with a citation to the source port that demonstrates it.
Where the three ports disagree, the disagreement is flagged in the "Open questions" section rather
than resolved by guessing, because a wrong assumption encoded here propagates into every port.

## Sources mined

All three ports were cloned and read in full (resolution logic plus test suites). The commit each
observation is pinned to:

| Port | Repository | Commit |
|---|---|---|
| .NET (origin) | `FtrOnOff/FtrIO` | `7e214d5b3d62d31333031413b43f69d9c7e65a7d` |
| Python | `FtrOnOff/ftrio-python` | `1c04c1c07200f0fdd13fce68e4b1c819b075420c` |
| Rust | `FtrOnOff/ftrio-rust` | `79b0b44742d9e34186ebdd2c86d6d6276b903465` |

Path conventions used in citations below:

- .NET: `FtrIO/FtrIO/...` for library, `FtrIO/FtrIOTests/...` for tests.
- Python: `ftrio/...` for library, `tests/...` for tests.
- Rust: `ftrio/src/...` for library, `ftrio/tests/...` for tests.

## Scope (repeated here so the catalogue is self-contained)

In scope, and therefore catalogued below: the six strategies given a user context (boolean;
percentage at the 0/100 boundaries only; blue-green; user targeting; attribute rules with every
operator; A/B with a user); override precedence; resolution order; the offline default; config
parsing with lowercase coercion of JSON booleans and numbers; and the error conditions.

Out of scope, and therefore not catalogued: percentage rollout and A/B with no user (they roll a
random number and cannot be asserted); reload-on-change and file watching; the provider pipeline and
buffer; and CLI source scanning. These are each a port's own concern.

---

## 1. Value grammar and the six strategies

The resolution engine routes a toggle's raw string value through an ordered chain of strategies. The
first strategy whose `can_handle` accepts the value decides the outcome via `should_execute`.
`BooleanStrategy` is always appended last as the fallback.

Cited engine: .NET `FtrIO/FtrIO/Classes/StrategyToggleParser.cs` (`GetToggleStatus`,
`BuildStrategyChain`); Python `ftrio/parsers/strategy_toggle_parser.py`
(`get_toggle_status`, `_build_strategy_chain`); Rust `ftrio/src/parsing/strategy_parser.rs`
(`get_toggle_status`, `StrategyToggleParser::new`).

### 1.1 Boolean (the fallback)

- Grammar: `true`, `false`, `1`, `0`. `true`/`false` are matched case-insensitively; `1`/`0` are
  exact digit strings.
- `should_execute` returns on for `true` (any case) and `1`; off for `false` (any case) and `0`.
- This is the last link in every chain, so a plain boolean always resolves even when richer
  strategies did not claim the value.
- Cite: .NET `FtrIO/FtrIO/Strategies/BooleanStrategy.cs`; Python
  `ftrio/strategies/boolean_strategy.py`; Rust `ftrio/src/strategies/boolean.rs` plus
  `is_boolean_value` / `parse_boolean_value` in `ftrio/src/strategies.rs`.
- Test cite: Python `tests/unit/test_app_settings_parser.py` (`1`, `true`, `True`, `TRUE` truthy;
  `0`, `false`, `False`, `FALSE` falsy); .NET `FtrIO/FtrIOTests/Integration/ConfigParserTests.cs`;
  Rust `ftrio/tests/config.rs` (`booleans_and_numbers_resolve_case_insensitively`).

### 1.2 Percentage rollout (boundaries only)

- Grammar: a value whose right-trimmed text ends with `%`, for example `25%`, `0%`, `100%`.
- Deterministic only at the boundaries: `0%` always resolves off; `100%` always resolves on. Every
  intermediate percentage rolls a random number per call and is therefore out of scope.
  - .NET / Python compute `random * 100 < percentage`, so `0%` gives `x < 0` (never) and `100%`
    gives `x < 100` where `x` is in `[0, 100)` (always).
  - Rust special-cases the boundaries directly (`0 => false`, `>= 100 => true`) and only rolls in
    between.
- Cite: .NET `FtrIO/FtrIO/Strategies/PercentageRolloutStrategy.cs`; Python
  `ftrio/strategies/percentage_rollout_strategy.py`; Rust `ftrio/src/strategies/percentage.rs`.
- See Open question O-3 for the divergence on out-of-range and non-integer percentages, which the
  fixtures deliberately avoid.

### 1.3 Blue-green

- Grammar: a value that names one of the configured known slots (case-insensitive, trimmed).
- `should_execute` returns on when the value equals `FtrIO:BlueGreen:CurrentSlot` (case-insensitive),
  off for any other known slot.
- Known slots and current slot come from `FtrIO:BlueGreen:KnownSlots` and
  `FtrIO:BlueGreen:CurrentSlot`.
- Cite: .NET `FtrIO/FtrIO/Strategies/BlueGreenStrategy.cs`; Python
  `ftrio/strategies/blue_green_strategy.py`; Rust `ftrio/src/strategies/blue_green.rs`.
- Test cite: Python `tests/unit/test_strategies.py`
  (`test_blue_green_strategy_should_execute_is_case_insensitive`); the .NET test appsettings sets
  `CurrentSlot: blue`, `KnownSlots: blue,green` with `StrategyBlueActive: blue` (on) and
  `StrategyGreenInactive: green` (off).
- Note: fixtures must always supply `KnownSlots` explicitly. When `KnownSlots` is empty the ports
  diverge (Rust falls back to `blue,green`; .NET/Python treat the known-slot set as empty), so the
  empty case is not exercised.

### 1.4 User targeting

- Grammar: a value prefixed `users:` followed by a comma-separated user-id list, for example
  `users:alice,bob`.
- `should_execute` returns on when the current user id is in the list (matched case-insensitively,
  entries trimmed, empty entries dropped); off when the user is not listed; off when there is no
  current user.
- Cite: .NET `FtrIO/FtrIO/Strategies/UserTargetingStrategy.cs`; Python
  `ftrio/strategies/user_targeting_strategy.py`; Rust `ftrio/src/strategies/user_targeting.rs`.
- Test cite: Python `tests/unit/test_context_strategies.py`
  (`test_user_targeting_strategy_should_execute_is_case_insensitive`, and the no-user case).

### 1.5 Attribute rules

Covered in full in section 2.

### 1.6 A/B testing (with a user)

- Grammar: `ab:<percentage>` or `ab:<percentage>:<salt>`.
- With a current user, the decision is deterministic: `computeBucket(user, key, salt) < percentage`.
  The bucket function is a byte-exact cross-language contract (section 6).
- With no user it rolls a random number and is out of scope.
- Cite: .NET `FtrIO/FtrIO/Strategies/ABTestStrategy.cs`; Python
  `ftrio/strategies/ab_test_strategy.py`; Rust `ftrio/src/strategies/ab_test.rs`.
- Test cite: pinned vectors in Python `tests/unit/test_ab_determinism.py` and Rust
  `ftrio/tests/ab_determinism.rs`.
- Worked expected results for the fixtures (from the pinned vectors, section 6): with user `alice`,
  `ab:85` is on (bucket 84 < 85), `ab:80` is off (84 not < 80); with user `alice`,
  `ab:50:round2` is on (bucket 2 < 50).
- See Open questions O-2 and O-4 for the divergences on out-of-range percentages and on the case of
  the `ab:` prefix, which the fixtures deliberately avoid.

---

## 2. The operator set for attribute rules

- Grammar: `attribute:<name> <operator> <expected>`. The operator is surrounded by single spaces.
- Operators, all evaluated case-insensitively on the values:
  - `equals`: attribute value equals expected.
  - `notEquals`: attribute value does not equal expected.
  - `startsWith`: attribute value starts with expected.
  - `endsWith`: attribute value ends with expected.
  - `contains`: attribute value contains expected.
  - `in`: attribute value is one of the comma-separated expected list.
  - `notIn`: attribute value is not one of the comma-separated expected list.
- Cite: .NET `FtrIO/FtrIO/Strategies/AttributeRuleStrategy.cs` (the `Operators` array and the
  `switch`); Python `ftrio/strategies/attribute_rule_strategy.py`; Rust
  `ftrio/src/strategies/attribute_rule.rs`.
- Test cite: Python `tests/unit/test_context_strategies.py`
  (`test_attribute_rule_strategy_equals_is_case_insensitive`,
  `test_attribute_rule_strategy_in_is_case_insensitive`, and the per-operator cases).

**Fixture construction constraint (agreed behaviour only):** the attribute-rule fixtures must always
supply the named attribute in the context, and must keep the attribute name, operator, and expected
value as single whitespace-free tokens (using comma lists without internal spaces for `in`/`notIn`).
Under those conditions all three ports agree exactly. The behaviour when the attribute is *absent*
diverges across ports (Open question O-5), so a missing-attribute fixture is deliberately not
authored; the spec's required coverage (a matching and a non-matching case per operator) is fully
satisfied with the attribute present.

---

## 3. Override precedence

- A per-user override in `TogglesOverrides` wins unconditionally, before any strategy is consulted.
- An override is only consulted when there is a context accessor and a current user id; with no user,
  overrides are ignored and evaluation falls through to the strategy chain.
- An override applies only to the matching user; other users get the toggle's normal value.
- Override values accept `true`/`false`/`1`/`0` (case-insensitive on `true`/`false`), as a JSON
  boolean, number, or string.
- The override table is keyed `TogglesOverrides:<ToggleKey>:<UserId>` in the flattened config.
- Cite: .NET `FtrIO/FtrIO/Classes/OverrideResolver.cs` and the override branch at the top of
  `StrategyToggleParser.GetToggleStatus`; Python `ftrio/override_resolver.py` and
  `strategy_toggle_parser.get_override`; Rust `ftrio/src/parsing/overrides.rs` and the override branch
  in `strategy_parser.rs`.
- Test cite: .NET `FtrIO/FtrIOTests/Unit/OverrideTests.cs`
  (`StrategyToggleParser_Override_WinsOverBooleanStrategyTrue`,
  `..._WinsOverBooleanStrategyFalse`, `..._DoesNotAffectOtherUsers`,
  `..._WinsOverPercentageStrategy`, and the no-user null case); Python `tests/unit/test_overrides.py`.

**Fixture construction constraint:** override fixtures must key the override on the same casing as the
context user id (for example override user `alice` with context user `alice`). Case-insensitive
override-key matching is a .NET `IConfiguration` artifact not shared by Python/Rust; this is the same
root cause as Open question O-1, so override fixtures keep casing aligned.

---

## 4. Resolution order

The order the engine applies, encoded by the fixtures:

1. No config file at all resolves on (the offline default; section 5).
2. A matching per-user override wins unconditionally.
3. Otherwise the value runs through the strategy chain, with `BooleanStrategy` last.

Cite: the top-to-bottom structure of `GetToggleStatus` in each engine file cited in section 1. Note
a benign ordering nuance: .NET consults the override before the offline check, while Rust checks
offline first; the observable outcome is identical because a config-less source has no overrides
table to match against, so no fixture can distinguish the two orderings.

---

## 5. The offline default

- A `config` of `null` in a fixture means "no config file exists at all". Every key then resolves to
  on, regardless of key name and regardless of context.
- Cite: .NET `ToggleParser.GetToggleStatus` / `StrategyToggleParser.GetToggleStatus`
  (`if (!_configFileExists) return true;`); Python `strategy_toggle_parser.get_toggle_status` and
  `config.app_settings_file_exists`; Rust `strategy_parser.rs` / `toggle_parser.rs`
  (`if !settings.present() return Ok(true)`).
- Test cite: .NET `ConfigParserTests.TestEverythingIsTreatedAsOnWhenAppSettingsFileIsMissing`;
  Python `test_app_settings_parser.test_missing_config_file_treats_every_toggle_as_on`; Rust
  `config.rs::no_config_file_defaults_every_toggle_to_on`.

---

## 6. Config parsing and coercion

- The wire contract is the nested `appsettings.json` shape with sections `FtrIO`, `Toggles`, and
  `TogglesOverrides`. Each port reads it exactly as it would a real config file.
- Access is by colon-delimited key over a flattened view of the nested JSON, mirroring the .NET
  `IConfiguration` indexer: `Toggles:<Key>`, `TogglesOverrides:<Key>:<User>`,
  `FtrIO:BlueGreen:CurrentSlot`, `FtrIO:BlueGreen:KnownSlots`.
- Value coercion into the string the strategy chain sees:
  - JSON boolean `true`/`false` becomes the string `true`/`false`. (.NET's `IConfiguration` yields
    `True`/`False`; Python and Rust yield lowercase; every downstream comparison is case-insensitive,
    so the observable behaviour is identical and the fixtures assume the lowercase form.)
  - JSON number becomes its text form (`1` becomes `"1"`, `85` becomes `"85"`).
  - JSON `null` is treated as absent.
- Cite: Python `ftrio/config.py` (`_stringify_configuration_value`, `_flatten_into`,
  `AppSettingsConfiguration.get_value`); Rust `ftrio/src/config.rs` (`value_to_config_string`,
  `navigate`, `coerce_bool`); .NET relies on `Microsoft.Extensions.Configuration` in
  `ToggleParser` / `StrategyToggleParser`. Both porting notes document the coercion explicitly
  (Rust `PORTING_NOTES.md` "Lowercase bool stringification"; Python `PORTING_NOTES.md` config section).
- Fixture note: because strategy expressions such as `25%`, `ab:85`, `users:alice,bob`, and `blue`
  are only meaningful as strings, they are authored as JSON strings; JSON booleans/numbers are used
  for plain boolean toggles and override values.

---

## 7. Error conditions

Canonical error names (each port maps them to its own error type):

- `DoesNotExist`: the toggle key is absent from `Toggles` (config present). Cite: .NET
  `ToggleDoesNotExistException` raised in `GetToggleStatus`; Python `ToggleDoesNotExistError`; Rust
  `ToggleError::DoesNotExist`. Test cite: .NET
  `ConfigParserTests.TestToggleDoesNotExistException...`; Python
  `test_app_settings_parser.test_present_file_with_missing_key_raises_does_not_exist`; Rust
  `config.rs::absent_key_does_not_exist`.
- `ParsedOutOfRange`: the value exists but no strategy can turn it into a decision (for example
  `"ASDF"`). Cite: .NET `ToggleParsedOutOfRangeException`; Python `ToggleParsedOutOfRangeError`;
  Rust `ToggleError::ParsedOutOfRange`. Test cite: .NET
  `ConfigParserTests.TestToggleParsedOutOfRangeException...`; Python
  `test_app_settings_parser.test_present_key_with_unparseable_value_raises_out_of_range`; Rust
  `config.rs::unparseable_value_is_parsed_out_of_range`.
- `AttributeMissing`: **not exercised by resolution fixtures.** In all three ports this error is about
  a *method* that was gated without a resolvable toggle key (the decorator / attribute-weaving API),
  not about a missing context attribute in an attribute rule. A missing context attribute makes the
  rule evaluate (it does not raise). Cite: .NET `ToggleAttributeMissingException` (used by the
  `[Toggle]` weaving); Python `ToggleAttributeMissingError` docstring ("a method is gated without a
  resolvable toggle key"); Rust `ToggleError::AttributeMissing { method_name }`. The decorator API is
  a per-port concern and out of scope, so `AttributeMissing` has no fixtures; it remains a reserved
  canonical name.

---

## 8. The A/B bucketing algorithm and pinned vectors

The bucket function, identical across all three ports:

1. Build the input `userId:toggleKey` when the salt is empty, else `userId:toggleKey:salt`.
2. Take the SHA-256 digest of the UTF-8 bytes.
3. Read the first four digest bytes as a little-endian signed 32-bit integer.
4. Take its absolute value modulo 100.

Cite: .NET `ABTestStrategy.ComputeBucket`; Python `ftrio/strategies/ab_test_strategy.compute_bucket`;
Rust `ftrio/src/strategies/ab_test.rs::compute_bucket`.

Pinned vectors (identical in Python `tests/unit/test_ab_determinism.py` and Rust
`ftrio/tests/ab_determinism.rs`, and equal to Appendix C of the spec):

| userId | toggleKey | salt | bucket |
|---|---|---|---|
| alice | TestingABTest | (empty) | 84 |
| bob | TestingABTest | (empty) | 68 |
| charlie | TestingABTest | (empty) | 89 |
| dave | TestingABTest | (empty) | 64 |
| alice | TestingABTestSalted | round2 | 2 |
| bob | TestingABTestSalted | round2 | 99 |

**Documented edge case (a known, deliberate cross-port divergence, not a fixture):** for the roughly
one-in-four-billion input whose first four hash bytes equal the minimum signed 32-bit value, Python
and Rust yield `2147483648` (arbitrary-precision `abs` / `i32::unsigned_abs`) before the modulo,
while .NET throws `OverflowException` on `Math.Abs(int.MinValue)`. The contract pins the Python/Rust
behaviour, as the spec instructs. None of the six pinned vectors hit this input, so no vector is
affected. Cite: Rust `PORTING_NOTES.md` "A/B `i32::MIN` edge case"; Python `PORTING_NOTES.md` "A/B
`int.MinValue` edge case".

---

## 9. Open questions and cross-port disagreements

These were flagged for the author rather than resolved by guessing. **O-1 has since been decided** and
is now part of the contract (see its entry, `SEMANTICS.md`, and `docs/PORT_CONFORMANCE_GAPS.md`);
it is kept here as the record of the decision. O-2 through O-7 remain documented-only: real
behavioural differences that no fixture pins today, listed so the author can decide later whether to
reconcile them in the ports and extend the contract. Each notes whether it touches the required
fixture coverage.

### O-1. Toggle-key case-insensitive matching — RESOLVED: it is part of the contract

> **Decision (settled).** Case-insensitive toggle-key matching is a required, deliberate part of the
> cross-language contract. Ports that match keys case-sensitively have a bug to fix; they do not get
> to opt out. This is recorded as intent in `SEMANTICS.md` ("Key access is case-insensitive") and
> pinned by `fixtures/resolution/boolean.json#boolean_key_case_insensitive_match`. The fixes for the
> two non-conforming ports are in `docs/PORT_CONFORMANCE_GAPS.md` (gap G-1) and `docs/port-fixes/`.
> The paragraphs below are kept as the record of *why* this was a decision rather than an obvious call.

The spec's Phase 3 boolean coverage requires "a case where the lookup key's casing differs from the
config key's casing to assert case-insensitive key matching." When mined, the three ports did **not**
agree on this:

- .NET matches keys case-insensitively, because `Microsoft.Extensions.Configuration` compares keys
  with `OrdinalIgnoreCase`. This is a framework artifact, not code the port wrote.
- Python looked keys up in a plain flattened dict with an exact `.get()` (`ftrio/config.py`), so it
  was case-sensitive.
- Rust navigated the JSON with exact `map.get(segment)` (`ftrio/src/config.rs::navigate`), so it was
  case-sensitive. Verified empirically at mining time: with config key `NewCheckout`, a lookup of
  `newcheckout` returned `DoesNotExist`.

Both porting notes had treated the *casing* of application-defined toggle keys as a per-language
convention, not part of the wire contract (Python `PORTING_NOTES.md` "Toggle keys follow the
language's method-naming convention"; Rust `PORTING_NOTES.md` "Naming convention"). Because this made
the behaviour genuinely divergent rather than an obvious call, it was raised to the author rather than
guessed. The author decided case-insensitive key matching **is** the contract; Python and Rust were
fixed to comply, and the conformance suite (via the fixture above) is now the acceptance test that
keeps them compliant.

### O-2. A/B percentage above 100 (does not touch required fixtures)

.NET and Python require the A/B percentage to be `0..=100` in `can_handle`, so `ab:150` is not
handled and falls through to a `ParsedOutOfRange` error. Rust parses the percentage as an unbounded
`u32`, so `ab:150` is handled and (with a user) resolves on. The required fixtures only use
`ab:85`, `ab:80`, and `ab:50:round2`, so no fixture exposes this; flagged for awareness only.

### O-3. Percentage above 100 or non-integer (does not touch required fixtures)

.NET and Python parse the percentage as a floating-point number and raise `ParsedOutOfRange` when it
is below 0 or above 100 (so `150%` errors), and accept decimals like `12.5%`. Rust parses an integer
`u32` and clamps `>= 100` to on (so `150%` resolves on), and rejects decimals (they fall through to
the boolean strategy and error). The required fixtures only use `0%` and `100%`, where all ports
agree; flagged for awareness only.

### O-4. Case of the `ab:` prefix (does not touch required fixtures)

.NET and Python recognise the `ab:` prefix case-insensitively; Rust matches it case-sensitively
(`strip_prefix("ab:")`). All required A/B fixtures use a lowercase `ab:` prefix, so no fixture is
affected; flagged for awareness only.

### O-5. Attribute rule with a missing context attribute (avoided by construction)

When the named attribute is absent from the context, .NET and Python return off for every operator
(fail closed); Rust returns on for the negative operators `notEquals` and `notIn` and off for the
rest. The attribute-rule fixtures avoid this by always supplying the attribute (section 2), so the
required matching/non-matching coverage per operator is unaffected. Flagged because it is a genuine
behavioural difference the author may want to reconcile in the ports later.

### O-6. Attribute rule parsing: whitespace split vs operator-marker scan (avoided by construction)

.NET and Python locate the first ` <operator> ` marker (padded with single spaces) and split around
it; Rust splits the rule body on whitespace into name / operator / remainder. For simple rules with
single-token name, operator, and expected value the two agree exactly. They can differ for expected
values that contain the operator words or irregular internal spacing. The fixtures use only simple,
single-token rules (section 2), so no fixture is affected.

### O-7. Whitespace around boolean values (avoided by construction)

Rust trims a boolean value before matching (`" true "` resolves on); .NET and Python do not (a padded
boolean is not recognised and errors). JSON boolean/number coercion never produces padded values, and
the fixtures never author padded boolean strings, so no fixture is affected.
