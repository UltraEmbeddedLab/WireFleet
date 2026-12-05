use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("widgets", |table| {
            table.id();
            table.foreign_id("dashboard_id").constrained().cascade_on_delete();
            table.foreign_id("variable_id").constrained().cascade_on_delete();
            table.string("kind");
            table.string("title").nullable();
            table.double("min").nullable();
            table.double("max").nullable();
            table.timestamps();

            table.index(["dashboard_id"]);
        })
        .await
}
