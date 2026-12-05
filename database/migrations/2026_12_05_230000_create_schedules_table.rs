use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("schedules", |table| {
            table.id();
            table.foreign_id("variable_id").constrained().cascade_on_delete();
            table.jsonb("value");
            table.time("at");
            table.integer("days");
            table.string("timezone").length(64);
            table.boolean("enabled").default(true);
            table.timestamp("last_run_at").nullable();
            table.timestamps();

            table.index(["variable_id"]);
        })
        .await
}
