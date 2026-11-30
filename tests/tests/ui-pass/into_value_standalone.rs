#[derive(toasty::IntoValue)]
enum r#Assign {
    #[column(variant = "open")]
    Todo,
}

fn main() {
    assert_eq!(toasty::stmt::Value::from(&r#Assign::Todo), "open");
    let _ = toasty::sql::query("SELECT ?1").bind(r#Assign::Todo);
}
