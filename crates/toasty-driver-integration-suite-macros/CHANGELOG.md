# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.12.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.11.0...toasty-driver-integration-suite-macros-v0.12.0) - 2026-12-05

### Other

- release v0.12.0 ([#1263](https://github.com/tokio-rs/toasty/pull/1263))
## [0.10.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.9.0...toasty-driver-integration-suite-macros-v0.10.0) - 2026-08-11

### Changed

- [**breaking**] `Capability::sql` now names the SQL dialect ([#1155])

[#1155]: https://github.com/tokio-rs/toasty/pull/1155

## [0.9.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.8.0...toasty-driver-integration-suite-macros-v0.9.0) - 2026-07-23

- Internal improvements only.

## [0.8.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.7.0...toasty-driver-integration-suite-macros-v0.8.0) - 2026-07-06

### Added

- infer `key` and `references` in `#[belongs_to]` ([#1063])

[#1063]: https://github.com/tokio-rs/toasty/pull/1063

## [0.7.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.6.1...toasty-driver-integration-suite-macros-v0.7.0) - 2026-05-29

### Added

- Add Turso driver with TransactionMode-aware concurrent writes ([#938])

### Changed

- [**breaking**] Deferred relation fields are now required ([#954])

[#938]: https://github.com/tokio-rs/toasty/pull/938
[#954]: https://github.com/tokio-rs/toasty/pull/954

## [0.6.1](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.6.0...toasty-driver-integration-suite-macros-v0.6.1) - 2026-05-16

- Internal improvements only.

## [0.6.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.5.0...toasty-driver-integration-suite-macros-v0.6.0) - 2026-05-14

- Internal improvements only

## [0.5.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.4.0...toasty-driver-integration-suite-macros-v0.5.0) - 2026-04-27

- Internal improvements only

## [0.3.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.2.0...toasty-driver-integration-suite-macros-v0.3.0) - 2026-04-03

### Other

- add badges to README ([#606](https://github.com/tokio-rs/toasty/pull/606))
- update README examples to use create! macro syntax ([#603](https://github.com/tokio-rs/toasty/pull/603))

## [0.2.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-macros-v0.0.0...toasty-driver-integration-suite-macros-v0.2.0) - 2026-03-30

### Added

- add scenario! proc-macro to reduce test model duplication ([#451](https://github.com/tokio-rs/toasty/pull/451))

### Other

- upgrade dependencies ([#598](https://github.com/tokio-rs/toasty/pull/598))
- configure readme field in workspace package metadata ([#597](https://github.com/tokio-rs/toasty/pull/597))
- organize imports and format code for consistency ([#595](https://github.com/tokio-rs/toasty/pull/595))
- update README status from Incubating to Preview ([#594](https://github.com/tokio-rs/toasty/pull/594))
- remove unsafe ([#480](https://github.com/tokio-rs/toasty/pull/480))
- fix API docs link and redesign crate index page ([#472](https://github.com/tokio-rs/toasty/pull/472))
- rename terminal query method .all() to .exec() ([#471](https://github.com/tokio-rs/toasty/pull/471))
- add nightly API docs link to README ([#469](https://github.com/tokio-rs/toasty/pull/469))
- add developer guide link to README ([#466](https://github.com/tokio-rs/toasty/pull/466))
- remove Cursor type and return Vec directly from query execution ([#448](https://github.com/tokio-rs/toasty/pull/448))
- add compile testing for documentation code snippets ([#446](https://github.com/tokio-rs/toasty/pull/446))
- cleanup llm context files ([#365](https://github.com/tokio-rs/toasty/pull/365))
- return errors from driver tests ([#319](https://github.com/tokio-rs/toasty/pull/319))
- Add database reset functionality (+ serial tests) ([#322](https://github.com/tokio-rs/toasty/pull/322))
- move more tests to the integration suite ([#277](https://github.com/tokio-rs/toasty/pull/277))
- move more tests to the integration test suite ([#275](https://github.com/tokio-rs/toasty/pull/275))
- move more tests to the test suite ([#273](https://github.com/tokio-rs/toasty/pull/273))
- move field_column_type.rs to integration test suite. ([#269](https://github.com/tokio-rs/toasty/pull/269))
- move more tests to integration suite. ([#265](https://github.com/tokio-rs/toasty/pull/265))
- extract integration tests to a reusable crate ([#263](https://github.com/tokio-rs/toasty/pull/263))
- remove auto-mapping many models to one table ([#225](https://github.com/tokio-rs/toasty/pull/225))
- Update readme ([#230](https://github.com/tokio-rs/toasty/pull/230))
- update readme to align with the working code ([#112](https://github.com/tokio-rs/toasty/pull/112))
- Switch Toasty to use proc macros for schema declaration ([#76](https://github.com/tokio-rs/toasty/pull/76))
- Fix typo in README.md ([#4](https://github.com/tokio-rs/toasty/pull/4))
- Initial commit
