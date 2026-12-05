//! Topic names, topic filters and how they match.

use std::collections::HashMap;

use crate::packet::{Publish, ReasonCode};

/// The prefix of MQTT 5.0 shared subscriptions (`$share/{group}/{filter}`).
pub const SHARED_SUBSCRIPTION_PREFIX: &str = "$share/";

/// The most levels a topic name or filter may have, as in Mosquitto. It keeps the subscription tree
/// shallow enough to walk recursively.
pub const MAX_LEVELS: usize = 200;

/// Whether `topic` can be published to: not empty, without wildcards and at most [`MAX_LEVELS`] deep.
pub fn is_valid_name(topic: &str) -> bool {
    !topic.is_empty()
        && topic.len() <= usize::from(u16::MAX)
        && !topic.contains(['+', '#'])
        && topic.split('/').count() <= MAX_LEVELS
}

/// Whether `filter` can be subscribed to: `+` fills a whole level and `#` only the last one.
pub fn is_valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > usize::from(u16::MAX) || filter.split('/').count() > MAX_LEVELS {
        return false;
    }

    let mut levels = filter.split('/').peekable();
    while let Some(level) = levels.next() {
        match level {
            "#" => return levels.peek().is_none(),
            "+" => {}
            _ if level.contains(['+', '#']) => return false,
            _ => {}
        }
    }
    true
}

/// Whether a message published to `topic` reaches a subscription to `filter`.
///
/// Filters starting with a wildcard do not match topics starting with `$`, such as `$SYS/...`.
pub fn matches(filter: &str, topic: &str) -> bool {
    if topic.starts_with('$') && filter.starts_with(['+', '#']) {
        return false;
    }

    let mut filter_levels = filter.split('/');
    let mut topic_levels = topic.split('/');
    loop {
        match (filter_levels.next(), topic_levels.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(expected), Some(actual)) if expected == actual => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// The topic aliases one side of a connection announced, which replace topic names in later
/// PUBLISH packets of the same connection.
#[derive(Default)]
pub(crate) struct TopicAliases {
    topics: HashMap<u16, String>,
}

impl TopicAliases {
    /// Restores the topic of a message that uses an alias, or remembers the alias it sets up.
    /// Fails with the reason to close the connection for.
    pub(crate) fn resolve(&mut self, publish: &mut Publish, maximum: u16) -> Result<(), ReasonCode> {
        let Some(alias) = publish.properties.topic_alias.take() else {
            return Ok(());
        };
        if alias > maximum {
            return Err(ReasonCode::TopicAliasInvalid);
        }

        if publish.topic.is_empty() {
            publish.topic = self.topics.get(&alias).cloned().ok_or(ReasonCode::ProtocolError)?;
        } else {
            self.topics.insert(alias, publish.topic.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_names_cannot_be_empty_or_contain_wildcards() {
        assert!(is_valid_name("sport/tennis/player1"));
        assert!(is_valid_name("/"));
        assert!(is_valid_name("$SYS/uptime"));
        assert!(!is_valid_name(""));
        assert!(!is_valid_name("sport/+"));
        assert!(!is_valid_name("sport/#"));
        assert!(!is_valid_name("sport+"));
    }

    #[test]
    fn filters_follow_the_wildcard_rules_of_the_specification() {
        for valid in [
            "#",
            "+",
            "sport/#",
            "sport/tennis/#",
            "+/tennis/#",
            "sport/+/player1",
            "/+",
            "+/+",
            "a//b",
        ] {
            assert!(is_valid_filter(valid), "{valid} should be valid");
        }
        for invalid in [
            "",
            "sport/tennis#",
            "sport/tennis/#/ranking",
            "sport+",
            "sport/+player",
            "#/a",
        ] {
            assert!(!is_valid_filter(invalid), "{invalid} should be invalid");
        }
    }

    #[test]
    fn topics_and_filters_are_limited_to_200_levels() {
        let deepest = vec!["a"; MAX_LEVELS].join("/");
        let too_deep = vec!["a"; MAX_LEVELS + 1].join("/");

        assert!(is_valid_name(&deepest));
        assert!(is_valid_filter(&deepest));
        assert!(!is_valid_name(&too_deep));
        assert!(!is_valid_filter(&too_deep));
    }

    #[test]
    fn multi_level_wildcards_match_the_parent_and_every_child() {
        assert!(matches("sport/tennis/player1/#", "sport/tennis/player1"));
        assert!(matches("sport/tennis/player1/#", "sport/tennis/player1/ranking"));
        assert!(matches(
            "sport/tennis/player1/#",
            "sport/tennis/player1/score/wimbledon"
        ));
        assert!(matches("sport/#", "sport"));
        assert!(matches("#", "sport/tennis"));
        assert!(!matches("sport/tennis/#", "sport/football"));
    }

    #[test]
    fn single_level_wildcards_match_exactly_one_level() {
        assert!(matches("sport/tennis/+", "sport/tennis/player1"));
        assert!(!matches("sport/tennis/+", "sport/tennis/player1/ranking"));
        assert!(!matches("sport/+", "sport"));
        assert!(matches("sport/+", "sport/"));
        assert!(matches("+/+", "/finance"));
        assert!(matches("/+", "/finance"));
        assert!(!matches("+", "/finance"));
    }

    #[test]
    fn plain_filters_match_only_the_same_topic() {
        assert!(matches("sport/tennis", "sport/tennis"));
        assert!(!matches("sport/tennis", "sport/Tennis"));
        assert!(!matches("sport/tennis", "sport/tennis/"));
        assert!(!matches("sport", "sport/tennis"));
    }

    #[test]
    fn topic_aliases_stand_for_the_topic_they_were_set_up_with() {
        let mut aliases = TopicAliases::default();
        let mut first = Publish::new("sensors/temperature", "20");
        first.properties.topic_alias = Some(2);
        assert_eq!(aliases.resolve(&mut first, 2), Ok(()));
        assert_eq!(first.properties.topic_alias, None);

        let mut second = Publish::new("", "21");
        second.properties.topic_alias = Some(2);
        aliases.resolve(&mut second, 2).unwrap();
        assert_eq!(second.topic, "sensors/temperature");

        let mut unknown = Publish::new("", "22");
        unknown.properties.topic_alias = Some(1);
        assert_eq!(aliases.resolve(&mut unknown, 2), Err(ReasonCode::ProtocolError));

        let mut too_high = Publish::new("sensors/humidity", "40");
        too_high.properties.topic_alias = Some(3);
        assert_eq!(aliases.resolve(&mut too_high, 2), Err(ReasonCode::TopicAliasInvalid));
    }

    #[test]
    fn leading_wildcards_do_not_match_dollar_topics() {
        assert!(!matches("#", "$SYS/uptime"));
        assert!(!matches("+/monitor/Clients", "$SYS/monitor/Clients"));
        assert!(matches("$SYS/#", "$SYS/uptime"));
        assert!(matches("$SYS/monitor/+", "$SYS/monitor/Clients"));
    }
}
