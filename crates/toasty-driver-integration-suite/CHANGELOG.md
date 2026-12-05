# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.12.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.11.0...toasty-driver-integration-suite-v0.12.0) - 2026-12-05

### Added

- support bounded and counted deletes ([#1364](https://github.com/tokio-rs/toasty/pull/1364))
- *(cli)* [**breaking**] ship toasty-cli as a standalone binary ([#1157](https://github.com/tokio-rs/toasty/pull/1157))
- support numeric updates on optional fields ([#1323](https://github.com/tokio-rs/toasty/pull/1323))
- support offset in includes ([#1123](https://github.com/tokio-rs/toasty/pull/1123))
- support limit in includes ([#1122](https://github.com/tokio-rs/toasty/pull/1122))
- let a read-only plan run without interactive transactions ([#1302](https://github.com/tokio-rs/toasty/pull/1302))

### Fixed

- *(engine)* select filter columns for batch-loaded nested children ([#1363](https://github.com/tokio-rs/toasty/pull/1363))
- *(engine)* keep empty selects as false-filter selects instead of empty VALUES ([#1359](https://github.com/tokio-rs/toasty/pull/1359))
- *(engine)* keep non-equality predicates in belongs_to subquery instead of dropping them ([#1358](https://github.com/tokio-rs/toasty/pull/1358))
- *(engine)* keep ordering filters inside belongs_to subqueries ([#1356](https://github.com/tokio-rs/toasty/pull/1356))
- *(macros)* [**breaking**] only generate get_by_* for field sets covering a unique index ([#1357](https://github.com/tokio-rs/toasty/pull/1357))
- *(engine)* collapse embedded field projection when lowering order by ([#1341](https://github.com/tokio-rs/toasty/pull/1341))
- *(sqlite)* store auto-increment integer keys at their full width ([#1339](https://github.com/tokio-rs/toasty/pull/1339))
- support tuple projections up to 16 fields in select ([#1296](https://github.com/tokio-rs/toasty/pull/1296))
- implement IntoExpr<List<T>> for &Vec<U> ([#1290](https://github.com/tokio-rs/toasty/pull/1290))
- *(db)* worker-gone channel errors return connection_lost, never panic ([#1244](https://github.com/tokio-rs/toasty/pull/1244))
- *(engine)* handle unsupported OR index filters without panicking ([#1288](https://github.com/tokio-rs/toasty/pull/1288))
- *(engine)* retain key lookups with additional key predicates ([#1284](https://github.com/tokio-rs/toasty/pull/1284))
- *(engine)* bind subquery inputs in key-value filters ([#1282](https://github.com/tokio-rs/toasty/pull/1282))
- *(engine)* exclude absent keys from relation membership ([#1271](https://github.com/tokio-rs/toasty/pull/1271))

### Other

- *(engine)* gate native delete limit on a capability ([#1366](https://github.com/tokio-rs/toasty/pull/1366))
- update jiff to 1.0 ([#1365](https://github.com/tokio-rs/toasty/pull/1365))
- bind PostgreSQL batch inserts as unnest arrays ([#1103](https://github.com/tokio-rs/toasty/pull/1103))
- cover eager belongs_to create via foreign key
## [0.11.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.10.0...toasty-driver-integration-suite-v0.11.0) - 2026-09-24

### Added

- Preload relations inside embedded types ([#1228])
- Explicit support for MariaDB ([#1227])
- Reference embedded relations with model values ([#1172])
- Support for jiff::tz::TimeZone as a model field type ([#1221])
- Unique Vec constraints on PostgreSQL ([#1199])
- Conditional execution in the exec program ([#1182])

### Fixed

- Allow variant-rooted includes on update queries ([#1237])
- Support `Not` operator in evaluation and type inference ([#1214])
- [**breaking**] Stop inferring batch insert IDs in MySQL ([#1194])
- Quote PostgreSQL enum type names correctly ([#1186])
- [**breaking**] Name new-type fields `inner` instead of `_0` ([#1183])

### Changed

- [**breaking**] Preserve target types in generated model fields ([#1249])

[#1172]: https://github.com/tokio-rs/toasty/pull/1172
[#1182]: https://github.com/tokio-rs/toasty/pull/1182
[#1183]: https://github.com/tokio-rs/toasty/pull/1183
[#1186]: https://github.com/tokio-rs/toasty/pull/1186
[#1194]: https://github.com/tokio-rs/toasty/pull/1194
[#1199]: https://github.com/tokio-rs/toasty/pull/1199
[#1214]: https://github.com/tokio-rs/toasty/pull/1214
[#1221]: https://github.com/tokio-rs/toasty/pull/1221
[#1227]: https://github.com/tokio-rs/toasty/pull/1227
[#1228]: https://github.com/tokio-rs/toasty/pull/1228
[#1237]: https://github.com/tokio-rs/toasty/pull/1237
[#1249]: https://github.com/tokio-rs/toasty/pull/1249

## [0.10.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.9.0...toasty-driver-integration-suite-v0.10.0) - 2026-08-11

### Added

- *(macros)* generate asc/desc on newtype embed fields ([#1180](https://github.com/tokio-rs/toasty/pull/1180))
- add network address types ([#1178](https://github.com/tokio-rs/toasty/pull/1178))
- *(macros)* generate ordering comparisons on newtype embed fields ([#1177](https://github.com/tokio-rs/toasty/pull/1177))
- accept #[belongs_to] fields in embedded types ([#1170](https://github.com/tokio-rs/toasty/pull/1170))

### Fixed

- *(engine)* omit previous cursor on first page ([#1153](https://github.com/tokio-rs/toasty/pull/1153))
- *(engine)* run post-lower simplify on detached IN-subquery statements ([#1138](https://github.com/tokio-rs/toasty/pull/1138))
- *(engine)* preserve pagination cursors through includes ([#1152](https://github.com/tokio-rs/toasty/pull/1152))
- preserve query offset when selecting one row ([#1151](https://github.com/tokio-rs/toasty/pull/1151))
- *(engine)* exclude null foreign keys from relation subqueries ([#1148](https://github.com/tokio-rs/toasty/pull/1148))
- *(engine)* make cursor pagination deterministic ([#1142](https://github.com/tokio-rs/toasty/pull/1142))
- *(engine)* lower newtype foreign keys in via includes ([#1137](https://github.com/tokio-rs/toasty/pull/1137))
- paginate with multiple order by keys ([#1124](https://github.com/tokio-rs/toasty/pull/1124))

### Other

- *(tests)* gate unreferenced-CTE pagination test off MySQL ([#1158](https://github.com/tokio-rs/toasty/pull/1158))
- *(core)* [**breaking**] name the SQL dialect on `Capability::sql` ([#1155](https://github.com/tokio-rs/toasty/pull/1155))
- *(tests)* remove redundant driver test executions ([#1144](https://github.com/tokio-rs/toasty/pull/1144))
## [0.9.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.8.0...toasty-driver-integration-suite-v0.9.0) - 2026-07-23

### Added

- support order_by in includes ([#1109](https://github.com/tokio-rs/toasty/pull/1109))
- relation link/unlink return a builder instead of executing eagerly ([#1118](https://github.com/tokio-rs/toasty/pull/1118))
- support serde_json::Value fields ([#1116](https://github.com/tokio-rs/toasty/pull/1116))
- support native JSON and JSONB column storage ([#1114](https://github.com/tokio-rs/toasty/pull/1114))
- [**breaking**] require explicit column types for JSON fields ([#1106](https://github.com/tokio-rs/toasty/pull/1106))
- support temporal Vec fields ([#1105](https://github.com/tokio-rs/toasty/pull/1105))
- filter associations in include ([#1089](https://github.com/tokio-rs/toasty/pull/1089))
- introduce Expr::Static for inline SQL literals, hook up LIMIT/OFFSET ([#1001](https://github.com/tokio-rs/toasty/pull/1001))
- support integer storage for enum discriminants ([#1101](https://github.com/tokio-rs/toasty/pull/1101))
- add upsert support ([#1091](https://github.com/tokio-rs/toasty/pull/1091))
- add #[shared] variant fields and enum-level #[index]/#[unique] ([#1078](https://github.com/tokio-rs/toasty/pull/1078))
- *(macros)* add enum-level rename_all for embedded enum labels ([#1083](https://github.com/tokio-rs/toasty/pull/1083))
- implement Scalar for unit enum embeds ([#1082](https://github.com/tokio-rs/toasty/pull/1082))
- add #[document] storage for embedded types with nested-path filtering ([#1028](https://github.com/tokio-rs/toasty/pull/1028))

### Fixed

- *(ddb)* type indexed key discovery as primary keys ([#1113](https://github.com/tokio-rs/toasty/pull/1113))
- *(postgresql)* decode NUMERIC array elements ([#1104](https://github.com/tokio-rs/toasty/pull/1104))
- roll back transactions when finalization fails ([#1102](https://github.com/tokio-rs/toasty/pull/1102))
- support any() on many-to-many relations ([#1097](https://github.com/tokio-rs/toasty/pull/1097))
- *(postgres)* store Vec<native-enum> as a native enum array on Postgres ([#1092](https://github.com/tokio-rs/toasty/pull/1092))
- *(engine)* compare composite-FK include filter against target fields ([#1086](https://github.com/tokio-rs/toasty/pull/1086))
- *(engine)* return None for optional belongs_to with NULL foreign key ([#1090](https://github.com/tokio-rs/toasty/pull/1090))
- *(engine)* lower IN-list over an embedded-field projection ([#1084](https://github.com/tokio-rs/toasty/pull/1084))
- *(macros)* let update! value expressions read the target's fields ([#1074](https://github.com/tokio-rs/toasty/pull/1074))
## [0.8.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.7.0...toasty-driver-integration-suite-v0.8.0) - 2026-07-06

### Added

- emit one toasty::query event per statement and propagate caller spans ([#1071])
- support #[version] optimistic concurrency on SQL drivers ([#1065])
- infer `key` and `references` in `#[belongs_to]` ([#1063])
- share columns across enum variants via #[column("name")] ([#1064])
- add escape support for like expr ([#1039])
- allow index on unit enum ([#1027])
- add between operator to query DSL ([#1029])
- support Option<EmbeddedType> model fields ([#1021])
- support composite unique indices ([#1018])
- support scalar terminal fields in has_many via ([#1012])

### Fixed

- avoid panic when updating a mixed enum to a unit variant ([#1069])
- fix decoding of OR'd variant filters ([#1067])
- make multi-key delete and update consistent ([#1053])
- truncate auto-generated index names that exceed the backend limit ([#1023])
- increment #[version] field on query-based updates ([#1022])
- fix boolean values in DynamoDB keys ([#945])

### Changed

- [**breaking**] make UpdateByKey returning columns explicit ([#1024])
- [**breaking**] unify per-model query structs into Query<T> ([#995])
- [**breaking**] remove the Register trait ([#1006])

[#945]: https://github.com/tokio-rs/toasty/pull/945
[#995]: https://github.com/tokio-rs/toasty/pull/995
[#1006]: https://github.com/tokio-rs/toasty/pull/1006
[#1012]: https://github.com/tokio-rs/toasty/pull/1012
[#1018]: https://github.com/tokio-rs/toasty/pull/1018
[#1021]: https://github.com/tokio-rs/toasty/pull/1021
[#1022]: https://github.com/tokio-rs/toasty/pull/1022
[#1023]: https://github.com/tokio-rs/toasty/pull/1023
[#1024]: https://github.com/tokio-rs/toasty/pull/1024
[#1027]: https://github.com/tokio-rs/toasty/pull/1027
[#1029]: https://github.com/tokio-rs/toasty/pull/1029
[#1039]: https://github.com/tokio-rs/toasty/pull/1039
[#1053]: https://github.com/tokio-rs/toasty/pull/1053
[#1063]: https://github.com/tokio-rs/toasty/pull/1063
[#1064]: https://github.com/tokio-rs/toasty/pull/1064
[#1065]: https://github.com/tokio-rs/toasty/pull/1065
[#1067]: https://github.com/tokio-rs/toasty/pull/1067
[#1069]: https://github.com/tokio-rs/toasty/pull/1069
[#1071]: https://github.com/tokio-rs/toasty/pull/1071

## [0.7.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.6.1...toasty-driver-integration-suite-v0.7.0) - 2026-05-29

### Added

- Field projection methods on Query/Many/One ([#987])
- [**breaking**] Increment, decrement, add, and subtract update operators ([#979])
- Update! macro for concise field updates ([#980])
- [**breaking**] Remove singular has-many create-builder methods ([#977])
- Raw SQL execution API ([#965])
- [**breaking**] Replace `#[deferred]` field attribute with `Deferred<T>` type wrapper ([#961])
- Support eager relation fields ([#958])
- Multi-step (via) has-many and has-one relations ([#890])
- Include multi-step via relations in queries ([#946])
- Turso driver with TransactionMode-aware concurrent writes ([#938])
- TransactionMode for SQLite lock-acquisition control ([#931])
- Support #[version] on tuple-newtype embeds of u64 ([#930])
- [**breaking**] Replace `#[serialize(json)]` with `toasty::Json<T>` wrapper ([#926])
- Expose primary-key type via Model::PrimaryKey ([#921])

### Fixed

- Lift relation-path LIKE into foreign-key subquery for correct filtering ([#992])
- Lift relation-path IN-subquery through BelongsTo chains for correct filtering ([#990])
- Make starts_with case-sensitive on SQLite and MySQL ([#983])
- Cap SQLite auto-increment integer storage at 4 bytes ([#969])
- Omit empty ExpressionAttributeValues on IS NULL / IS NOT NULL scans in DynamoDB ([#940])
- [**breaking**] Scope `.ilike()` operator to PostgreSQL only ([#937])
- Respect `pair` attribute in `#[has_one]` macro ([#927])

[#890]: https://github.com/tokio-rs/toasty/pull/890
[#921]: https://github.com/tokio-rs/toasty/pull/921
[#926]: https://github.com/tokio-rs/toasty/pull/926
[#927]: https://github.com/tokio-rs/toasty/pull/927
[#930]: https://github.com/tokio-rs/toasty/pull/930
[#931]: https://github.com/tokio-rs/toasty/pull/931
[#937]: https://github.com/tokio-rs/toasty/pull/937
[#938]: https://github.com/tokio-rs/toasty/pull/938
[#940]: https://github.com/tokio-rs/toasty/pull/940
[#946]: https://github.com/tokio-rs/toasty/pull/946
[#958]: https://github.com/tokio-rs/toasty/pull/958
[#961]: https://github.com/tokio-rs/toasty/pull/961
[#965]: https://github.com/tokio-rs/toasty/pull/965
[#969]: https://github.com/tokio-rs/toasty/pull/969
[#977]: https://github.com/tokio-rs/toasty/pull/977
[#979]: https://github.com/tokio-rs/toasty/pull/979
[#980]: https://github.com/tokio-rs/toasty/pull/980
[#983]: https://github.com/tokio-rs/toasty/pull/983
[#987]: https://github.com/tokio-rs/toasty/pull/987
[#990]: https://github.com/tokio-rs/toasty/pull/990
[#992]: https://github.com/tokio-rs/toasty/pull/992

## [0.6.1](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.6.0...toasty-driver-integration-suite-v0.6.1) - 2026-05-16

### Added

- .select() projections through HasMany relations ([#894])
- Chain relation methods on Many for multi-step queries ([#903])
- Order by multiple fields ([#901])

### Fixed

- Support composite foreign keys in relation-chain queries ([#915])
- Enable belongs_to with embed-typed primary keys ([#912])
- Support composite keys in equality comparisons ([#906])
- Improved syntax and error messages for composite-key belongs_to ([#905])
- Multiple order_by expressions are now combined instead of replacing ([#899])

[#894]: https://github.com/tokio-rs/toasty/pull/894
[#899]: https://github.com/tokio-rs/toasty/pull/899
[#901]: https://github.com/tokio-rs/toasty/pull/901
[#903]: https://github.com/tokio-rs/toasty/pull/903
[#905]: https://github.com/tokio-rs/toasty/pull/905
[#906]: https://github.com/tokio-rs/toasty/pull/906
[#912]: https://github.com/tokio-rs/toasty/pull/912
[#915]: https://github.com/tokio-rs/toasty/pull/915

## [0.6.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.5.0...toasty-driver-integration-suite-v0.6.0) - 2026-05-14

### Added

- Statement operations (push, extend, clear, pop, remove_at, remove) for Vec<scalar> fields ([#880], [#887])
- Vec<scalar> support across PostgreSQL, MySQL, SQLite, and DynamoDB ([#866], [#872])
- Connection pool automatically detects and recovers from broken connections and backend restarts ([#867], [#874])
- Custom index names via the index macro ([#842])
- Auto ID proxying for embedded tuple-newtype types ([#836])
- .select() column projection through model relations ([#820], [#827])
- Optimized IN-list binding as array parameters on PostgreSQL ([#818])
- Full-table scan support for DynamoDB ([#821])
- #[deferred] attribute for lazy-loaded fields in models and embedded types ([#793], [#799])
- Backward pagination support ([#757])
- Case-insensitive pattern matching with ilike() ([#801])
- latest_by() query to fetch the most recent record by a field ([#707])
- Filter queries by fields on associated models ([#781])
- all() filter method for associations ([#784])

### Fixed

- Record equality and comparison operations now work correctly with cast rules ([#838])

[#707]: https://github.com/tokio-rs/toasty/pull/707
[#757]: https://github.com/tokio-rs/toasty/pull/757
[#781]: https://github.com/tokio-rs/toasty/pull/781
[#784]: https://github.com/tokio-rs/toasty/pull/784
[#793]: https://github.com/tokio-rs/toasty/pull/793
[#799]: https://github.com/tokio-rs/toasty/pull/799
[#801]: https://github.com/tokio-rs/toasty/pull/801
[#818]: https://github.com/tokio-rs/toasty/pull/818
[#820]: https://github.com/tokio-rs/toasty/pull/820
[#821]: https://github.com/tokio-rs/toasty/pull/821
[#827]: https://github.com/tokio-rs/toasty/pull/827
[#836]: https://github.com/tokio-rs/toasty/pull/836
[#838]: https://github.com/tokio-rs/toasty/pull/838
[#842]: https://github.com/tokio-rs/toasty/pull/842
[#866]: https://github.com/tokio-rs/toasty/pull/866
[#867]: https://github.com/tokio-rs/toasty/pull/867
[#872]: https://github.com/tokio-rs/toasty/pull/872
[#874]: https://github.com/tokio-rs/toasty/pull/874
[#880]: https://github.com/tokio-rs/toasty/pull/880
[#887]: https://github.com/tokio-rs/toasty/pull/887

## [0.5.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.4.0...toasty-driver-integration-suite-v0.5.0) - 2026-04-27

### Added

- String prefix filtering with `starts_with` and `like` operators ([#745])
- Connection pool configuration to Db builder ([#759])
- Optimistic concurrency control for DynamoDB with `#[version]` attribute ([#694])
- Array syntax for partition/local macro attributes ([#738])
- `pair` attribute to disambiguate `has_many`/`has_one` relationships ([#746])
- `Limit::Offset` support in DynamoDB driver ([#674])
- Float type support ([#687])
- Native database enum type support for embedded enums ([#665])
- Multi-column composite index support ([#664])

### Fixed

- Preserve non-reference constraints when lifting BelongsTo subqueries ([#777])
- Deduplicated GetByKey input keys and strengthened HashIndex invariants ([#750])
- Support for raw identifier fields in model schema ([#761])
- Nested includes no longer overwritten when sharing a prefix ([#699])
- [**breaking**] `.first()` returns first row instead of panicking on multiple matches ([#693])

[#664]: https://github.com/tokio-rs/toasty/pull/664
[#665]: https://github.com/tokio-rs/toasty/pull/665
[#674]: https://github.com/tokio-rs/toasty/pull/674
[#687]: https://github.com/tokio-rs/toasty/pull/687
[#693]: https://github.com/tokio-rs/toasty/pull/693
[#694]: https://github.com/tokio-rs/toasty/pull/694
[#699]: https://github.com/tokio-rs/toasty/pull/699
[#738]: https://github.com/tokio-rs/toasty/pull/738
[#745]: https://github.com/tokio-rs/toasty/pull/745
[#746]: https://github.com/tokio-rs/toasty/pull/746
[#750]: https://github.com/tokio-rs/toasty/pull/750
[#759]: https://github.com/tokio-rs/toasty/pull/759
[#761]: https://github.com/tokio-rs/toasty/pull/761
[#777]: https://github.com/tokio-rs/toasty/pull/777

## [0.4.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.3.0...toasty-driver-integration-suite-v0.4.0) - 2026-04-11

### Added

- add field shorthand syntax support to create! macro ([#650](https://github.com/tokio-rs/toasty/pull/650))
- support unsigned integer primary keys in DynamoDB ([#617](https://github.com/tokio-rs/toasty/pull/617))
- add support for newtype embedded structs ([#634](https://github.com/tokio-rs/toasty/pull/634))
- auto-discover related models through fields ([#635](https://github.com/tokio-rs/toasty/pull/635))
- support boxed and smart pointer foreign keys in has_many relations ([#630](https://github.com/tokio-rs/toasty/pull/630))

### Other

- make FieldName::app_name optional to support unnamed fields ([#633](https://github.com/tokio-rs/toasty/pull/633))

## [0.3.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.2.0...toasty-driver-integration-suite-v0.3.0) - 2026-04-03

### Added

- [**breaking**] bring back `db.transaction_builder()` API, add non-trait methods for `executor.transaction()` ([#625](https://github.com/tokio-rs/toasty/pull/625))
- add IN list support to query macro filter expressions ([#605](https://github.com/tokio-rs/toasty/pull/605))
- automatic global model discovery with `models!(crate::*)` using the `inventory` crate ([#614](https://github.com/tokio-rs/toasty/pull/614))
- [**breaking**] add `ModelSet` and `models!` macro to replace `.register::<T>()` ([#615](https://github.com/tokio-rs/toasty/pull/615))

### Fixed

- make Assignment<T> Send + Sync by removing boxed closures ([#627](https://github.com/tokio-rs/toasty/pull/627))
- remove bogus `impl<T: IntoExpr<T>> IntoExpr<List<T>> for &T` ([#621](https://github.com/tokio-rs/toasty/pull/621))

### Other

- signature change on Connection trait ([#626](https://github.com/tokio-rs/toasty/pull/626))
- push pagination handling into engine ([#610](https://github.com/tokio-rs/toasty/pull/610))
- add badges to README ([#606](https://github.com/tokio-rs/toasty/pull/606))
- update README examples to use create! macro syntax ([#603](https://github.com/tokio-rs/toasty/pull/603))

## [0.2.0](https://github.com/tokio-rs/toasty/compare/toasty-driver-integration-suite-v0.0.0...toasty-driver-integration-suite-v0.2.0) - 2026-03-30

### Added

- implement string discriminants for embedded enums ([#580](https://github.com/tokio-rs/toasty/pull/580))
- add IntoAssignment trait and has-many update combinators ([#576](https://github.com/tokio-rs/toasty/pull/576))
- add ORDER BY, LIMIT, and OFFSET support to query! macro ([#540](https://github.com/tokio-rs/toasty/pull/540))
- make query structs clone ([#554](https://github.com/tokio-rs/toasty/pull/554))
- implement basic query! macro with filter support ([#533](https://github.com/tokio-rs/toasty/pull/533))
- add count() method to Query ([#534](https://github.com/tokio-rs/toasty/pull/534))
- remove batch filter methods for primary keys ([#524](https://github.com/tokio-rs/toasty/pull/524))
- support has-one conditional updates with existence checks on NoSQL drivers ([#506](https://github.com/tokio-rs/toasty/pull/506))
- add pagination support for composite-key queries on NoSQL drivers ([#484](https://github.com/tokio-rs/toasty/pull/484))
- support model-level key attribute with plain field names ([#457](https://github.com/tokio-rs/toasty/pull/457))
- add scenario! proc-macro to reduce test model duplication ([#451](https://github.com/tokio-rs/toasty/pull/451))
- redesign create\! macro syntax (v2) ([#444](https://github.com/tokio-rs/toasty/pull/444))
- add Bijection type for field-to-column mappings ([#433](https://github.com/tokio-rs/toasty/pull/433))
- support update and delete statements in toasty::batch ([#428](https://github.com/tokio-rs/toasty/pull/428))
- support create statements in toasty::batch ([#417](https://github.com/tokio-rs/toasty/pull/417))
- implement batch queries for sending multiple independent queries in a single round-trip ([#411](https://github.com/tokio-rs/toasty/pull/411))
- implement runtime serialization codegen for #[serialize(json)] fields ([#404](https://github.com/tokio-rs/toasty/pull/404))
- support indexing embedded enum variant fields ([#401](https://github.com/tokio-rs/toasty/pull/401))
- support indexing embedded struct fields ([#399](https://github.com/tokio-rs/toasty/pull/399))
- create macro ([#398](https://github.com/tokio-rs/toasty/pull/398))
- filter on embedded enum variants ([#389](https://github.com/tokio-rs/toasty/pull/389))
- embedded enums with fields ([#381](https://github.com/tokio-rs/toasty/pull/381))
- add support for limit(n) queries. ([#368](https://github.com/tokio-rs/toasty/pull/368))
- embedded unit enums ([#355](https://github.com/tokio-rs/toasty/pull/355))
- support embedded structs as field types ([#299](https://github.com/tokio-rs/toasty/pull/299))

### Fixed

- emit record not found ([#592](https://github.com/tokio-rs/toasty/pull/592))
- strip ExprCast from IsNull/IsNotNull to fix is_none() panic on Option<Uuid> columns  ([#584](https://github.com/tokio-rs/toasty/pull/584))
- make create! macro syntax to be consistent with tuple and array ([#525](https://github.com/tokio-rs/toasty/pull/525))
- reflect correct type in statement generics ([#517](https://github.com/tokio-rs/toasty/pull/517))
- remove ordered comparison methods from embedded enum codegen ([#474](https://github.com/tokio-rs/toasty/pull/474))
- update IntoExpr comment to use List<Model> syntax ([#467](https://github.com/tokio-rs/toasty/pull/467))
- update IntoExpr comment to use List<Model> syntax ([#465](https://github.com/tokio-rs/toasty/pull/465))
- split composite KV filters in engine and enable batch update test ([#442](https://github.com/tokio-rs/toasty/pull/442))
- enable ignored nested preload tests and DRY up set_returning_field ([#441](https://github.com/tokio-rs/toasty/pull/441))
- correct batch_load_index for nested HasMany→HasOne inserts with auto-increment IDs ([#440](https://github.com/tokio-rs/toasty/pull/440))
- lower ORDER BY expressions ([#439](https://github.com/tokio-rs/toasty/pull/439))
- restore fixed-precision jiff formatting and add driver encoding assertions ([#437](https://github.com/tokio-rs/toasty/pull/437))
- preload HasOne<Option<_>> and refactor ExprLet to Vec bindings ([#402](https://github.com/tokio-rs/toasty/pull/402))
- DDB N+1 Select Fix ([#380](https://github.com/tokio-rs/toasty/pull/380))

### Other

- upgrade dependencies ([#598](https://github.com/tokio-rs/toasty/pull/598))
- configure readme field in workspace package metadata ([#597](https://github.com/tokio-rs/toasty/pull/597))
- organize imports and format code for consistency ([#595](https://github.com/tokio-rs/toasty/pull/595))
- add tests for default and mixed string discriminant enums ([#593](https://github.com/tokio-rs/toasty/pull/593))
- update README status from Incubating to Preview ([#594](https://github.com/tokio-rs/toasty/pull/594))
- add regression tests for field ordering in update operations ([#583](https://github.com/tokio-rs/toasty/pull/583))
- update assert_struct! to use new anonymous struct syntax ([#585](https://github.com/tokio-rs/toasty/pull/585))
- switch Assignments to BTreeMap with multi-value support ([#566](https://github.com/tokio-rs/toasty/pull/566))
- make Connection public and Db stateless ([#569](https://github.com/tokio-rs/toasty/pull/569))
- rename PoolConnection to Connection and move to db/connection.rs ([#561](https://github.com/tokio-rs/toasty/pull/561))
- remove async_trait reexport from toasty-core ([#539](https://github.com/tokio-rs/toasty/pull/539))
- remove std-util crate ([#538](https://github.com/tokio-rs/toasty/pull/538))
- reorganize integration test modules with consistent naming ([#529](https://github.com/tokio-rs/toasty/pull/529))
- move batch, page, and create_many into stmt module ([#526](https://github.com/tokio-rs/toasty/pull/526))
- rename unwrap methods to expect for consistency and clarity ([#518](https://github.com/tokio-rs/toasty/pull/518))
- distinguish between single-row and multi-row updates with type system ([#514](https://github.com/tokio-rs/toasty/pull/514))
- refactor tests to use reusable scenario definitions ([#511](https://github.com/tokio-rs/toasty/pull/511))
- reorganize model and relation types under schema module ([#505](https://github.com/tokio-rs/toasty/pull/505))
- rename relation query method from `.get()` to `.exec()` ([#509](https://github.com/tokio-rs/toasty/pull/509))
- move driver types from toasty to toasty_core ([#492](https://github.com/tokio-rs/toasty/pull/492))
- simplify batch filtering with in_list helper and remove tuple IntoExpr impl ([#477](https://github.com/tokio-rs/toasty/pull/477))
- remove unsafe ([#480](https://github.com/tokio-rs/toasty/pull/480))
- add batch rollback tests ([#478](https://github.com/tokio-rs/toasty/pull/478))
- rename test scenarios to describe relationship patterns ([#476](https://github.com/tokio-rs/toasty/pull/476))
- fix API docs link and redesign crate index page ([#472](https://github.com/tokio-rs/toasty/pull/472))
- rename terminal query method .all() to .exec() ([#471](https://github.com/tokio-rs/toasty/pull/471))
- add nightly API docs link to README ([#469](https://github.com/tokio-rs/toasty/pull/469))
- add developer guide link to README ([#466](https://github.com/tokio-rs/toasty/pull/466))
- replace mod.rs files with named module files ([#463](https://github.com/tokio-rs/toasty/pull/463))
- rename toasty::stmt::Select to toasty::stmt::Query ([#460](https://github.com/tokio-rs/toasty/pull/460))
- remove Cursor type and return Vec directly from query execution ([#448](https://github.com/tokio-rs/toasty/pull/448))
- Add support for filtering parents by has_many associations ([#447](https://github.com/tokio-rs/toasty/pull/447))
- add batch create tests for array and vec inputs ([#445](https://github.com/tokio-rs/toasty/pull/445))
- add compile testing for documentation code snippets ([#446](https://github.com/tokio-rs/toasty/pull/446))
- Allow tuples to be used as batch expressions for nested creates ([#443](https://github.com/tokio-rs/toasty/pull/443))
- Add offset ([#438](https://github.com/tokio-rs/toasty/pull/438))
- Revert "feat: add Bijection type for field-to-column mappings ([#433](https://github.com/tokio-rs/toasty/pull/433))" ([#436](https://github.com/tokio-rs/toasty/pull/436))
- Add proper errors for missing embed registration ([#435](https://github.com/tokio-rs/toasty/pull/435))
- Add comprehensive batch tests for association-scoped statements ([#429](https://github.com/tokio-rs/toasty/pull/429))
- Dynamic batch support ([#415](https://github.com/tokio-rs/toasty/pull/415))
- Add scope-depth-aware expression walker and refactor callers ([#414](https://github.com/tokio-rs/toasty/pull/414))
- Use associated type on IntoStatement for output cardinality ([#412](https://github.com/tokio-rs/toasty/pull/412))
- Add comprehensive nested preload integration tests ([#409](https://github.com/tokio-rs/toasty/pull/409))
- Support deeply nested association preloading ([#311](https://github.com/tokio-rs/toasty/pull/311))
- add missing single-level preload permutations ([#403](https://github.com/tokio-rs/toasty/pull/403))
- Interactive transactions ([#376](https://github.com/tokio-rs/toasty/pull/376))
- rm Arc from Schema.db field. ([#387](https://github.com/tokio-rs/toasty/pull/387))
- ExprMatch simplification ([#383](https://github.com/tokio-rs/toasty/pull/383))
- Connection per Db ([#379](https://github.com/tokio-rs/toasty/pull/379))
- Add transaction isolation levels and read-only mode to Operation::Transaction ([#375](https://github.com/tokio-rs/toasty/pull/375))
- wrap multi-op ExecPlan in BEGIN...COMMIT for atomicity ([#370](https://github.com/tokio-rs/toasty/pull/370))
- minor test cleanup ([#367](https://github.com/tokio-rs/toasty/pull/367))
- cleanup llm context files ([#365](https://github.com/tokio-rs/toasty/pull/365))
- Implement `#[default]` and `#[update]` field attributes ([#353](https://github.com/tokio-rs/toasty/pull/353))
- support OR queries over primary key ([#350](https://github.com/tokio-rs/toasty/pull/350))
- move Model.fields -> ModelRoot ([#347](https://github.com/tokio-rs/toasty/pull/347))
- Properly implement Bytes primitive ([#345](https://github.com/tokio-rs/toasty/pull/345))
- Add {update/delete}_by_id snippets ([#308](https://github.com/tokio-rs/toasty/pull/308))
- Fix #317 ([#342](https://github.com/tokio-rs/toasty/pull/342))
- Add is_none() and is_some() filter methods for Option fields ([#337](https://github.com/tokio-rs/toasty/pull/337))
- Migrate last tests to using errors. ([#339](https://github.com/tokio-rs/toasty/pull/339))
- use == operator for variable comparisons in tests ([#340](https://github.com/tokio-rs/toasty/pull/340))
- Remove Id type ([#334](https://github.com/tokio-rs/toasty/pull/334))
- support partial updates for embedded structs ([#325](https://github.com/tokio-rs/toasty/pull/325))
- add .not() method on Expr<bool> for NOT queries ([#315](https://github.com/tokio-rs/toasty/pull/315))
- return errors from driver tests ([#319](https://github.com/tokio-rs/toasty/pull/319))
- Add database reset functionality (+ serial tests) ([#322](https://github.com/tokio-rs/toasty/pull/322))
- Add database migration CLI tool ([#271](https://github.com/tokio-rs/toasty/pull/271))
- support or queries ([#305](https://github.com/tokio-rs/toasty/pull/305))
- allow embedded struct fields in queries ([#303](https://github.com/tokio-rs/toasty/pull/303))
- move Capability to Driver ([#300](https://github.com/tokio-rs/toasty/pull/300))
- UnsupportedFeature ([#294](https://github.com/tokio-rs/toasty/pull/294))
- move more tests to the integration suite ([#277](https://github.com/tokio-rs/toasty/pull/277))
- move more tests to the integration test suite ([#275](https://github.com/tokio-rs/toasty/pull/275))
- move more tests to the integration suite ([#274](https://github.com/tokio-rs/toasty/pull/274))
- move more tests to the test suite ([#273](https://github.com/tokio-rs/toasty/pull/273))
- move more tests to the integration suite ([#270](https://github.com/tokio-rs/toasty/pull/270))
- move field_column_type.rs to integration test suite. ([#269](https://github.com/tokio-rs/toasty/pull/269))
- Move more tests to the integration suite ([#268](https://github.com/tokio-rs/toasty/pull/268))
- move more tests to integration suite. ([#265](https://github.com/tokio-rs/toasty/pull/265))
- extract integration tests to a reusable crate ([#263](https://github.com/tokio-rs/toasty/pull/263))
- remove auto-mapping many models to one table ([#225](https://github.com/tokio-rs/toasty/pull/225))
- Update readme ([#230](https://github.com/tokio-rs/toasty/pull/230))
- update readme to align with the working code ([#112](https://github.com/tokio-rs/toasty/pull/112))
- Switch Toasty to use proc macros for schema declaration ([#76](https://github.com/tokio-rs/toasty/pull/76))
- Fix typo in README.md ([#4](https://github.com/tokio-rs/toasty/pull/4))
- Initial commit
