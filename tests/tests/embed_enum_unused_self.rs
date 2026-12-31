//! Regression test for https://github.com/tokio-rs/toasty/issues/1402
//!
//! The variant selectors of an embedded enum's create builder do not read
//! `self`. They carry the variant's span, so Clippy attributes them to user
//! code. Fails under `cargo clippy` if they trip `unused_self`.
#![deny(clippy::unused_self)]
#![allow(dead_code)]

#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: u64,

    status: Status,
}

#[derive(Debug, toasty::Embed)]
enum Status {
    Active,

    Banned {
        by_id: u64,

        #[belongs_to(key = by_id)]
        by: toasty::Deferred<User>,
    },
}

#[test]
fn derive_compiles() {}
