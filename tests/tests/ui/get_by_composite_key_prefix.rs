#[derive(Debug, toasty::Model)]
#[key(first_id, second_id)]
struct Pair {
    first_id: i64,
    second_id: i64,
}

async fn query(db: &mut toasty::Db) {
    // `first_id` alone matches many rows, so there is no `get_by_first_id`;
    // use `filter_by_first_id` instead.
    let _ = Pair::get_by_first_id(db, 1).await;
}

fn main() {}
