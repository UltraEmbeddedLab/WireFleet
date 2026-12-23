use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::models::{ApiKey, Device};

#[singleton]
pub struct DeviceTokens;

impl RequestGuard for DeviceTokens {
    type User = Device;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<Device>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        // A device with a certificate proves who it is with it, so its token alone no longer works...
        let device = Device::find_by_token(token).await?;
        Ok(device.filter(|device| device.certificate_fingerprint.is_none()))
    }
}

#[singleton]
pub struct ApiKeys;

impl RequestGuard for ApiKeys {
    type User = ApiKey;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<ApiKey>> {
        match request.bearer_token() {
            Some(key) => ApiKey::authenticate(key).await,
            None => Ok(None),
        }
    }
}
