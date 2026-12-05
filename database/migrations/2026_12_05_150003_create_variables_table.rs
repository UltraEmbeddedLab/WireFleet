use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("variables", |table| {
            table.id();
            table.foreign_uuid("device_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("key").length(64);
            table.string("value_type");
            table.string("permission");
            table.string("unit").length(32).nullable();
            table.jsonb("last_value").nullable();
            table.timestamp("last_value_at").nullable();
            table.jsonb("desired_value").nullable();
            table.timestamp("desired_value_at").nullable();
            table.timestamps();

            table.unique(["device_id", "key"]);
        })
        .await
}
