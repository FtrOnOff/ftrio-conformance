# Changelog

All notable changes to the FtrIO conformance contract are recorded here. The suite is semver-tagged;
each port pins a version, so every entry below is a deliberate contract change a port adopts on
purpose.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres
to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). For a conformance suite, "semver"
means:

- **major**: a change that can make a previously-passing port fail (a new required behaviour, a
  changed expected result, a new fixture a port must now satisfy).
- **minor**: additive coverage that a conforming port already satisfies (extra fixtures for behaviour
  ports already implement correctly).
- **patch**: fixes to fixtures, schemas, docs, or tooling that do not change what a port must do.

## [Unreleased]

### Added

- Initial contract, mined from the three shipped ports (`FtrOnOff/FtrIO` `7e214d5`,
  `FtrOnOff/ftrio-python` `1c04c1c`, `FtrOnOff/ftrio-rust` `79b0b44`).
- JSON Schemas for the two case kinds (`schema/resolution-case.schema.json`,
  `schema/bucket-case.schema.json`).
- Resolution fixtures for boolean values (including case-insensitive value and key matching),
  percentage boundaries, blue-green, user targeting, all seven attribute operators, A/B (reusing the
  pinned buckets), overrides, precedence, errors, and the offline default.
- The pinned A/B bucket vectors (`fixtures/bucket/ab-vectors.json`), verbatim from the Python and Rust
  suites.
- Reference runners in Rust and Python (`reference/`) that prove the fixtures against a real port.
- The cross-port matrix driver and hidden `conformance-resolve` CLI subcommands (Phase 6).

### Contract decisions

- **Case-insensitive toggle-key matching is required** (open question O-1). The .NET origin provides
  this via `Microsoft.Extensions.Configuration`; the Python and Rust ports were case-sensitive and are
  treated as bugs, fixed via the patches in `docs/port-fixes/`. This is a **major**-level requirement
  for any port that was previously case-sensitive.
- The A/B `int.MinValue` edge case is pinned to the Python/Rust behaviour (`2147483648` before the
  modulo); .NET throws on that single input, which no pinned vector reaches.
- Smaller cross-port divergences (O-2 through O-7 in `docs/BEHAVIOUR_CATALOGUE.md`) are deliberately
  not encoded; the fixtures stay inside the agreed behaviour.
