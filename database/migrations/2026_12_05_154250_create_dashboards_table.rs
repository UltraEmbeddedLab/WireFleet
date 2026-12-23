use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("dashboards", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("share_token").nullable().unique();
            table.timestamps();

            table.index(["workspace_id"]);
        })
        .await
}
