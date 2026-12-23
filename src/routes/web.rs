use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use laravel::rate_limit::Limit;
use laravel::routing::resource;

use crate::http::handlers::{
    alarms, conversations, dashboard, dashboards, devices, invitations, new_password, password_reset_link,
    registration, rollouts, schedules, session, shared_dashboards, templates, triggers, variables, welcome, widgets,
    workspaces,
};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);
    route.get("/join/{token}", invitations::show);
    route
        .get("/shared/{token}", shared_dashboards::show)
        .middleware(Throttle::per_minute(300).bucket("shared-dashboards"));

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/register", registration::create);
        route
            .post("/register", registration::store)
            .middleware(Throttle::per_minute(5).bucket("registration"));
        route.get("/login", session::create);
        route
            .post("/login", session::store)
            .middleware(Throttle::per_minute(20).bucket("login"));
        route.get("/forgot-password", password_reset_link::create);
        route
            .post("/forgot-password", password_reset_link::store)
            .middleware(Throttle::per_minute(6).bucket("password-reset"));
        route.get("/reset-password/{token}", new_password::create);
        route
            .post("/reset-password", new_password::store)
            .middleware(Throttle::per_minute(6).bucket("new-password"));
    });

    route.middleware(Authenticate).group(|route| {
        route.get("/dashboard", dashboard::show);
        route.post("/logout", session::destroy);
        resource!(workspaces);
        resource!(workspaces::devices).shallow();
        resource!(devices::variables).shallow();
        resource!(devices::token).single();
        resource!(devices::certificate).single();
        resource!(devices::firmware).single();
        resource!(workspaces::firmware).shallow();
        resource!(workspaces::rollouts).shallow();
        resource!(rollouts::activation).single();
        resource!(workspaces::dashboards).shallow();
        resource!(workspaces::live).single();
        resource!(workspaces::alarms);
        resource!(alarms::acknowledgement).single();
        resource!(workspaces::triggers).shallow();
        resource!(triggers::activation).single();
        resource!(workspaces::schedules).shallow();
        resource!(schedules::activation).single();
        resource!(workspaces::templates).shallow();
        resource!(templates::template_variables).shallow();
        resource!(templates::template_triggers).shallow();
        resource!(dashboards::sharing).single();
        resource!(dashboards::widgets).shallow();
        resource!(widgets::position).single();
        resource!(variables::desired_value).single();
        resource!(variables::history).single();
        resource!(variables::readings);
        resource!(workspaces::members);
        route.delete("/invitations/{invitation}", invitations::destroy);
        route.get("/join/{token}/acceptance", invitations::acceptance::create);
        route.post("/join/{token}/acceptance", invitations::acceptance::store);
        resource!(workspaces::settings).single();
        resource!(workspaces::audit);
        resource!(workspaces::api_keys).shallow();
        resource!(workspaces::conversations).shallow();
        // Every message costs money at the AI provider...
        route
            .middleware(Throttle::per_minute(10).and(Limit::per_day(200)).bucket("assistant"))
            .group(|route| {
                resource!(conversations::messages);
                resource!(conversations::decision).single();
            });
    });

    route.fallback(async || laravel::abort(404));
}
