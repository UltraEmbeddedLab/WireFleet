//! Topic names, topic filters and how they match.

/// The prefix of MQTT 5.0 shared subscriptions (`$share/{group}/{filter}`).
pub const SHARED_SUBSCRIPTION_PREFIX: &str = "$share/";

/// Whether `topic` can be published to: not empty and without wildcards.
pub fn is_valid_name(topic: &str) -> bool {
    !topic.is_empty() && topic.len() <= usize::from(u16::MAX) && !topic.contains(['+', '#'])
}

/// Whether `filter` can be subscribed to: `+` fills a whole level and `#` only the last one.
pub fn is_valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > usize::from(u16::MAX) {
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
    fn leading_wildcards_do_not_match_dollar_topics() {
        assert!(!matches("#", "$SYS/uptime"));
        assert!(!matches("+/monitor/Clients", "$SYS/monitor/Clients"));
        assert!(matches("$SYS/#", "$SYS/uptime"));
        assert!(matches("$SYS/monitor/+", "$SYS/monitor/Clients"));
    }
}
