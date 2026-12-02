use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("activity_log", |table| {
            table.id();
            table.string("log_name").nullable().index();
            table.text("description");
            table.string("subject_type").nullable();
            table.foreign_id("subject_id").nullable();
            table.index(["subject_type", "subject_id"]).name("subject");
            table.string("event").nullable();
            table.string("causer_type").nullable();
            table.foreign_id("causer_id").nullable();
            table.index(["causer_type", "causer_id"]).name("causer");
            table.json("attribute_changes").nullable();
            table.json("properties").nullable();
            table.timestamps();
        })
        .await
}
