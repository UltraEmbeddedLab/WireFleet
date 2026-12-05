mod devices;
mod users;

use laravel::db::seeder;

pub use devices::devices;
pub use users::users;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    users().await?;
    devices().await?;

    Ok(())
}
