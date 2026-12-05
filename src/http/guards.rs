use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::models::Device;

#[singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = Device;

    async fn user(&self, request: &Request) -> laravel::Result<Option<Device>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        Device::find_by_token(token).await
    }
}
