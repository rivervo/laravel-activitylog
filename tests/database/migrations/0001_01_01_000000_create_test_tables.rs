use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name").nullable();
            table.string("email").nullable();
            table.string("password").nullable();
            table.remember_token();
            table.string("text").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await?;

    tx.schema()
        .create("articles", |table| {
            table.id();
            table.string("name").nullable();
            table.string("text").nullable();
            table.timestamps();
            table.soft_deletes();
            table.foreign_id("user_id").nullable();
            table.json("json").nullable();
            table.string("status").nullable();
            table.timestamp("published_at").nullable();
        })
        .await
}
