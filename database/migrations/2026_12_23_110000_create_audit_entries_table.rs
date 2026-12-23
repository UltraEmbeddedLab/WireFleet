use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_entries", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.string("api_key").nullable();
            table.string("source");
            table.string("action");
            table.text("subject");
            table.text("details").nullable();
            table.timestamp("created_at");

            table.index(["workspace_id", "created_at"]);
            table.index(["user_id"]);
            table.index(["created_at"]);
        })
        .await
}
