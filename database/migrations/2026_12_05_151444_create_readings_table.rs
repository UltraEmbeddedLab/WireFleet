use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("readings", |table| {
            table.id();
            table.foreign_id("variable_id").constrained().cascade_on_delete();
            table.jsonb("value");
            table.timestamp("recorded_at");

            table.unique(["variable_id", "recorded_at"]);
        })
        .await
}
