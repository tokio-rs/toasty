#[derive(Debug, toasty::Model)]
struct User {
    #[key]
    id: i64,

    #[index]
    country: String,
}

async fn query(db: &mut toasty::Db) {
    // A non-unique index matches many rows, so there is no `get_by_country`;
    // use `filter_by_country` instead.
    let _ = User::get_by_country(db, "US").await;
}

fn main() {}
