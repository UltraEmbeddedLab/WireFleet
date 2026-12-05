use std::collections::HashMap;

use crate::packet::SubscriptionOptions;

/// One client's subscription to one topic filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Subscriber {
    pub(crate) options: SubscriptionOptions,
    pub(crate) identifier: Option<u32>,
}

/// Topic filters arranged by level, so a message only visits the branches that can match it.
#[derive(Default)]
pub(crate) struct SubscriptionTree {
    root: Node,
}

#[derive(Default)]
struct Node {
    children: HashMap<String, Node>,
    subscribers: HashMap<String, Subscriber>,
}

impl SubscriptionTree {
    /// Adds or replaces a subscription, returning whether the client was already subscribed.
    pub(crate) fn insert(&mut self, filter: &str, client_id: &str, subscriber: Subscriber) -> bool {
        let node = filter.split('/').fold(&mut self.root, |node, level| {
            node.children.entry(level.to_owned()).or_default()
        });

        node.subscribers.insert(client_id.to_owned(), subscriber).is_some()
    }

    pub(crate) fn remove(&mut self, filter: &str, client_id: &str) -> bool {
        let levels: Vec<&str> = filter.split('/').collect();
        remove(&mut self.root, &levels, client_id)
    }

    /// Every subscription whose filter matches `topic`. A client with several matching filters
    /// appears once per filter.
    pub(crate) fn matches(&self, topic: &str) -> Vec<(&str, &Subscriber)> {
        let levels: Vec<&str> = topic.split('/').collect();
        let mut found = Vec::new();
        collect(&self.root, &levels, topic.starts_with('$'), &mut found);
        found
    }
}

fn remove(node: &mut Node, levels: &[&str], client_id: &str) -> bool {
    let Some((level, rest)) = levels.split_first() else {
        return node.subscribers.remove(client_id).is_some();
    };
    let Some(child) = node.children.get_mut(*level) else {
        return false;
    };

    let removed = remove(child, rest, client_id);
    if child.subscribers.is_empty() && child.children.is_empty() {
        node.children.remove(*level);
    }
    removed
}

/// `dollar_topic` keeps wildcards in the first level from matching topics such as `$SYS/...`.
fn collect<'a>(node: &'a Node, levels: &[&str], dollar_topic: bool, found: &mut Vec<(&'a str, &'a Subscriber)>) {
    if !dollar_topic && let Some(everything) = node.children.get("#") {
        add(everything, found);
    }

    match levels.split_first() {
        None => add(node, found),
        Some((level, rest)) => {
            if !dollar_topic && let Some(any) = node.children.get("+") {
                collect(any, rest, false, found);
            }
            if let Some(exact) = node.children.get(*level) {
                collect(exact, rest, false, found);
            }
        }
    }
}

fn add<'a>(node: &'a Node, found: &mut Vec<(&'a str, &'a Subscriber)>) {
    found.extend(
        node.subscribers
            .iter()
            .map(|(client_id, subscriber)| (client_id.as_str(), subscriber)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::QoS;

    fn subscriber(identifier: u32) -> Subscriber {
        Subscriber {
            options: SubscriptionOptions {
                qos: QoS::AtLeastOnce,
                ..SubscriptionOptions::default()
            },
            identifier: Some(identifier),
        }
    }

    fn matching(tree: &SubscriptionTree, topic: &str) -> Vec<(String, u32)> {
        let mut found: Vec<(String, u32)> = tree
            .matches(topic)
            .into_iter()
            .map(|(client, subscriber)| (client.to_owned(), subscriber.identifier.unwrap()))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn finds_exact_and_wildcard_subscriptions() {
        let mut tree = SubscriptionTree::default();
        tree.insert("sport/tennis/player1", "a", subscriber(1));
        tree.insert("sport/tennis/+", "b", subscriber(2));
        tree.insert("sport/#", "c", subscriber(3));
        tree.insert("#", "d", subscriber(4));
        tree.insert("sport/football", "e", subscriber(5));

        assert_eq!(
            matching(&tree, "sport/tennis/player1"),
            [("a".into(), 1), ("b".into(), 2), ("c".into(), 3), ("d".into(), 4)]
        );
        assert_eq!(matching(&tree, "sport"), [("c".into(), 3), ("d".into(), 4)]);
        assert_eq!(matching(&tree, "weather"), [("d".into(), 4)]);
    }

    #[test]
    fn lists_a_client_once_per_matching_filter() {
        let mut tree = SubscriptionTree::default();
        tree.insert("a/+", "client", subscriber(1));
        tree.insert("a/b", "client", subscriber(2));

        assert_eq!(matching(&tree, "a/b"), [("client".into(), 1), ("client".into(), 2)]);
    }

    #[test]
    fn leading_wildcards_skip_dollar_topics() {
        let mut tree = SubscriptionTree::default();
        tree.insert("#", "all", subscriber(1));
        tree.insert("+/uptime", "any", subscriber(2));
        tree.insert("$SYS/#", "system", subscriber(3));

        assert_eq!(matching(&tree, "$SYS/uptime"), [("system".into(), 3)]);
    }

    #[test]
    fn replacing_and_removing_subscriptions() {
        let mut tree = SubscriptionTree::default();

        assert!(!tree.insert("a/+/c", "client", subscriber(1)));
        assert!(tree.insert("a/+/c", "client", subscriber(2)));
        assert_eq!(matching(&tree, "a/b/c"), [("client".into(), 2)]);

        assert!(tree.remove("a/+/c", "client"));
        assert!(!tree.remove("a/+/c", "client"));
        assert!(!tree.remove("never/subscribed", "client"));
        assert!(tree.matches("a/b/c").is_empty());
        assert!(tree.root.children.is_empty());
    }
}
