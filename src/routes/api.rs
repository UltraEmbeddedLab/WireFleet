use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::{ApiKeys, DeviceTokens};
use crate::http::handlers::api::{alarms, desired_value, devices, history, templates};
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

    route
        .prefix("/v1")
        .middleware(Authenticate::via::<ApiKeys>())
        .middleware(Throttle::per_minute(300).bucket("api-keys"))
        .scope_bindings()
        .group(|route| {
            route.get("/devices", devices::index);
            route.post("/devices", devices::store);
            route.get("/devices/{device}", devices::show);
            route.patch("/devices/{device}", devices::update);
            route.delete("/devices/{device}", devices::destroy);
            route.get("/devices/{device}/variables/{variable:key}/history", history::show);
            route.put(
                "/devices/{device}/variables/{variable:key}/desired-value",
                desired_value::update,
            );
            route.get("/alarms", alarms::index);
            route.get("/templates", templates::index);
        });
}
