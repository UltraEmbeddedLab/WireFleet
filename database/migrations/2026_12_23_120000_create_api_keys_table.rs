use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("api_keys", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table
                .foreign_id("created_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("name");
            table.string("key_hash").unique();
            table.string("ending").length(4);
            table.string("scope");
            table.timestamp("expires_at").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.index(["workspace_id"]);
            table.index(["created_by_id"]);
        })
        .await
}
