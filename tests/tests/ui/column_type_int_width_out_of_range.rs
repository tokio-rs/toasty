// `int(N)` and `uint(N)` only accept widths from 1 to 8 bytes; no backend
// has a wider integer column.

#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: i64,

    #[column(type = int(9))]
    count: i64,

    #[column(type = uint(0))]
    flags: u64,
}

fn main() {}
