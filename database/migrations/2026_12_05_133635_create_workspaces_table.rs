use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspaces", |table| {
            table.id();
            table.string("name");
            table.integer("retention_days").nullable();
            table.boolean("assistant_enabled").default(false);
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("user_workspace", |table| {
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role");
            table.timestamps();

            table.unique(["workspace_id", "user_id"]);
            table.index(["user_id"]);
        })
        .await
}
