use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invitations", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("email");
            table.string("role");
            table.string("token_hash").unique();
            table.timestamp("expires_at");
            table.timestamps();

            table.unique(["workspace_id", "email"]);
        })
        .await
}
