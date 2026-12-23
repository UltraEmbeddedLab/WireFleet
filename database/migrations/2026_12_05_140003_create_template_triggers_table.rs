use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("template_triggers", |table| {
            table.id();
            table.foreign_id("template_id").constrained().cascade_on_delete();
            table
                .foreign_id("template_variable_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
            table.string("condition");
            table.string("severity").default("warning");
            table.jsonb("threshold").nullable();
            table.jsonb("clear_threshold").nullable();
            table.integer("hold_minutes").nullable();
            table.integer("offline_minutes").nullable();
            table.string("email").nullable();
            table.string("webhook_url").length(2048).nullable();
            table.text("webhook_secret").nullable();
            table.boolean("alert_on_clear").default(false);
            table.timestamps();

            table.index(["template_id"]);
            table.index(["template_variable_id"]);
        })
        .await
}
