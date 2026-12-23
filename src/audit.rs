//! Who changed what in a workspace, for its owners and admins. Handlers record each change right
//! after it took effect.

use laravel::model::create;

use crate::models::{Action, ApiKey, AuditEntry, Source, User};

/// Who did something.
#[derive(Clone, Copy)]
pub enum Actor<'a> {
    /// A member, on the website.
    Member(&'a User),
    /// The assistant prepared it, and the member approved it.
    Assistant(&'a User),
    /// A program with an API key.
    Program(&'a ApiKey),
}

impl<'a> From<&'a User> for Actor<'a> {
    fn from(user: &'a User) -> Self {
        Actor::Member(user)
    }
}

impl<'a> From<&'a ApiKey> for Actor<'a> {
    fn from(key: &'a ApiKey) -> Self {
        Actor::Program(key)
    }
}

pub async fn record(
    actor: impl Into<Actor<'_>>,
    workspace_id: u64,
    action: Action,
    subject: &str,
    details: &str,
) -> laravel::Result<()> {
    let (source, user_id, api_key) = match actor.into() {
        Actor::Member(user) => (Source::Web, Some(user.id), None),
        Actor::Assistant(user) => (Source::Assistant, Some(user.id), None),
        Actor::Program(key) => (Source::Api, None, Some(key.name.clone())),
    };
    create!(AuditEntry {
        workspace_id,
        user_id,
        api_key,
        source,
        action,
        subject,
        details: (!details.is_empty()).then(|| details.to_owned()),
    })
    .await?;

    Ok(())
}

/// What differs between the old and the new values of some fields, such as `Name: Pump → Fan`.
pub fn changes<const N: usize>(fields: [(&str, String, String); N]) -> String {
    let changed: Vec<String> = fields
        .into_iter()
        .filter(|(_, old, new)| old != new)
        .map(|(name, old, new)| format!("{name}: {old} → {new}"))
        .collect();

    changed.join("; ")
}

/// A value that may be missing, for `changes`.
pub fn or_none(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::{changes, or_none};

    #[test]
    fn only_changed_fields_are_told() {
        let changed = changes([
            ("Name", "Pump".to_owned(), "Fan".to_owned()),
            ("Unit", "°C".to_owned(), "°C".to_owned()),
            ("Readings kept", or_none(None::<i32>), or_none(Some(30))),
        ]);

        assert_eq!(changed, "Name: Pump → Fan; Readings kept: none → 30");
    }
}
