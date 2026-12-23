use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_conversations", |table| {
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
        })
        .await?;

    tx.schema()
        .alter("agent_conversation_messages", |table| {
            table
                .foreign("conversation_id")
                .references("agent_conversations", "id")
                .cascade_on_delete();
        })
        .await
}
