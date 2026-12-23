use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alarms", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_uuid("device_id").constrained().cascade_on_delete();
            table.foreign_id("trigger_id").nullable().constrained().null_on_delete();
            table.string("severity").default("warning");
            table.text("title");
            table.jsonb("value").nullable();
            table.timestamp("started_at");
            table.timestamp("cleared_at").nullable();
            table.timestamp("acknowledged_at").nullable();
            table
                .foreign_id("acknowledged_by_id")
                .nullable()
                .references("users")
                .null_on_delete();

            table.index(["workspace_id", "started_at"]);
            table.index(["device_id", "started_at"]);
            table.index(["trigger_id"]);
            table.index(["workspace_id", "cleared_at"]);
        })
        .await?;

    tx.schema()
        .create("alarm_deliveries", |table| {
            table.id();
            table.foreign_id("alarm_id").constrained().cascade_on_delete();
            table.string("channel");
            table.jsonb("message");
            table.string("status");
            table.integer("attempts").default(0);
            table.timestamp("next_attempt_at");
            table.string("last_error").nullable();
            table.timestamp("sent_at").nullable();

            table.index(["alarm_id"]);
            table.index(["status", "next_attempt_at"]);
        })
        .await?;

    // Triggers that fire already have no alarm yet, so they check their condition anew...
    db::query!(tx, "UPDATE triggers SET firing = false WHERE firing")
        .update()
        .await?;

    Ok(())
}
