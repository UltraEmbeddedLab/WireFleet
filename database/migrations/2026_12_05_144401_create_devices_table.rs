use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("devices", |table| {
            table.uuid("id").primary();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("template_id").nullable().constrained().null_on_delete();
            table.string("name");
            table.string("token_hash").unique();
            table.timestamp("last_seen_at").nullable();
            table.timestamps();

            table.index(["workspace_id"]);
        })
        .await
}
