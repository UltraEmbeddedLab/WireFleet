use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("rollouts", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table
                .foreign_id("firmware_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.string("version").length(64);
            table.string("tag").nullable();
            table.integer("at_a_time");
            table.integer("pause_after");
            table.integer("forgiven").default(0);
            table.string("state").length(16);
            table.timestamp("ended_at").nullable();
            table.timestamps();

            table.index(["workspace_id"]);
            table.index(["firmware_id"]);
        })
        .await?;

    tx.schema()
        .create("rollout_devices", |table| {
            table.id();
            table.foreign_id("rollout_id").constrained().cascade_on_delete();
            table.foreign_uuid("device_id").constrained().cascade_on_delete();
            table.string("state").length(16);
            table.string("error").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("ended_at").nullable();

            table.unique(["rollout_id", "device_id"]);
            table.index(["device_id"]);
        })
        .await
}
