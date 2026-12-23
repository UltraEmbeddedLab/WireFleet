use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::{alarms, mqtt, retention, rollouts, routes, schedules, triggers};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).api(routes::api::routes).health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .with_ticks(|ticks, _| {
            // Devices are marked as seen well within the dashboard's five-minute online window...
            ticks
                .every(1.minutes(), mqtt::tick)
                .name("mqtt")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), triggers::tick)
                .name("triggers")
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), alarms::deliver)
                .name("alerts")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), schedules::tick)
                .name("schedules")
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), rollouts::tick)
                .name("rollouts")
                .when(|host| host.is_server());
            ticks
                .every(1.hours(), retention::tick)
                .name("retention")
                .when(|host| host.is_server());
        })
}

pub fn create() -> Application {
    configure().create()
}
