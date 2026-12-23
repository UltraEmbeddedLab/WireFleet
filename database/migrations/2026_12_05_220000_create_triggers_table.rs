use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("triggers", |table| {
            table.id();
            table.foreign_uuid("device_id").constrained().cascade_on_delete();
            table
                .foreign_id("variable_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("template_trigger_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.string("condition");
            table.string("severity").default("warning");
            table.jsonb("threshold").nullable();
            table.jsonb("clear_threshold").nullable();
            table.integer("hold_minutes").nullable();
            table.integer("offline_minutes").nullable();
            table.string("email").nullable();
            table.string("webhook_url").length(2048).nullable();
            table.text("webhook_secret").nullable();
            table.boolean("enabled").default(true);
            table.boolean("alert_on_clear").default(false);
            table.boolean("firing").default(false);
            table.timestamp("holding_since").nullable();
            table.timestamp("fired_at").nullable();
            table.timestamps();

            table.index(["device_id"]);
            table.index(["variable_id"]);
            table.unique(["template_trigger_id", "device_id"]);
        })
        .await
}
