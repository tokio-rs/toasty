#[derive(toasty::Model)]
struct User {
    #[key]
    #[auto]
    id: uuid::Uuid,

    #[has_many]
    articles: toasty::Deferred<Vec<Article>>,
}

#[derive(toasty::Model)]
struct Article {
    #[key]
    #[auto]
    id: uuid::Uuid,

    #[index]
    author_id: uuid::Uuid,

    #[belongs_to]
    author: toasty::Deferred<User>,

    #[index]
    reviewer_id: uuid::Uuid,

    #[belongs_to]
    reviewer: toasty::Deferred<User>,
}

fn main() {}
