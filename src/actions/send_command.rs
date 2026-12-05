use laravel::model::update;
use serde_json::{Map, Value};

use crate::live;
use crate::models::{Device, Variable};
use crate::mqtt::Server;

/// Asks a device to apply a value to one of its read & write variables: stores it as the desired
/// value until the device reports it, sends it right away when the device is connected over MQTT,
/// and refreshes the pages that show the device.
pub async fn send_command(mut variable: Variable, device: &Device, value: Value) -> laravel::Result<()> {
    update!(variable {
        desired_value: Some(value.clone()),
        desired_value_at: Some(laravel::now().timestamp()),
    })
    .await?;

    laravel::resolve::<Server>()
        .await?
        .send(device.id, Map::from_iter([(variable.key.clone(), value)]));
    live::device_changed(device).await;

    Ok(())
}
