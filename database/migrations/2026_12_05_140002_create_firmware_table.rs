use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("firmware", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("version").length(64);
            table.big_integer("size");
            table.string("sha256").length(64);
            table.timestamps();

            table.unique(["workspace_id", "version"]);
        })
        .await
}
