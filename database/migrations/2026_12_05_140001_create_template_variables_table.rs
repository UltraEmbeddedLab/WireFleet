use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("template_variables", |table| {
            table.id();
            table.foreign_id("template_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("key").length(64);
            table.string("value_type");
            table.string("permission");
            table.string("unit").length(32).nullable();
            table.timestamps();

            table.unique(["template_id", "key"]);
        })
        .await
}
