use serde_json::{Map, Value};

use crate::models::{Device, Permission, Variable};

/// The desired values a device has not reported back yet, by variable key.
pub async fn pending_commands(device: &Device) -> laravel::Result<Map<String, Value>> {
    let variables = device
        .variables()
        .filter(Variable::permission.eq(Permission::ReadWrite))
        .get()
        .await?;

    Ok(variables
        .iter()
        .filter_map(|variable| {
            variable
                .pending_value()
                .map(|value| (variable.key.clone(), value.clone()))
        })
        .collect())
}
