use laravel::db::seeder;
use laravel::model::create;

use crate::actions::create_personal_workspace;
use crate::models::User;

#[seeder]
pub async fn users() -> laravel::Result<()> {
    let user = create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
    })
    .await?;

    create_personal_workspace(&user).await?;

    Ok(())
}
