use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("devices", |table| {
            table.uuid("id").primary();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("template_id").nullable().constrained().null_on_delete();
            table.string("name");
            table.string("token_hash").unique();
            table.string("certificate_fingerprint").length(64).nullable().unique();
            table.timestamp("certificate_expires_at").nullable();
            table.timestamp("last_seen_at").nullable();
            table.timestamps();

            table.index(["workspace_id"]);
        })
        .await
}
