use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::DeviceTokens;
use crate::http::handlers::values;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .prefix("/v1")
        .middleware(Authenticate::via::<DeviceTokens>())
        .middleware(Throttle::per_minute(120).bucket("device-values"))
        .group(|route| {
            route.get("/values", values::index);
            route.post("/values", values::store);
        });

    route.fallback(async || laravel::abort(404));
}
