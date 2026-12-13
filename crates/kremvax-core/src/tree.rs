//! Building a thread tree from events (spec section 5.3).

use std::collections::{HashMap, HashSet};

use nostr::prelude::*;

use crate::post::{Post, classify};

/// Following parents upward gives up after this many steps.
pub const MAX_DEPTH: usize = 1000;

/// One post in a thread tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub event: Event,
    /// `None` only for the thread's first post.
    pub parent: Option<EventId>,
    pub children: Vec<EventId>,
    /// True when the reply's real parent is not available, so it was placed
    /// directly under the thread's first post.
    pub missing_parent: bool,
}

/// A thread's first post and all of its replies, arranged as a tree.
#[derive(Debug, Clone)]
pub struct ThreadTree {
    pub root: EventId,
    nodes: HashMap<EventId, Node>,
}

/// One line of a depth-first walk through a tree.
#[derive(Debug, Clone)]
pub struct Line<'a> {
    pub node: &'a Node,
    pub depth: usize,
    /// Box-drawing prefix such as `│  ├─ `, empty for the first post.
    pub prefix: String,
    /// Prefix for lines drawn under this post, such as its body. It keeps
    /// the tree's vertical lines going, including the one down to this
    /// post's own replies, and indents three columns past the post's line.
    pub continuation: String,
}

impl ThreadTree {
    /// Build the tree for the thread started by `root` from any collection of
    /// events. Events that do not belong to the thread are ignored, and
    /// duplicates are dropped by id.
    pub fn build<'a, I>(root: &Event, events: I) -> Self
    where
        I: IntoIterator<Item = &'a Event>,
    {
        // Parent of every candidate reply, as the event itself states it.
        let mut stated: HashMap<EventId, (EventId, Option<EventId>, Event)> = HashMap::new();
        for event in events {
            if event.id == root.id {
                continue;
            }
            match classify(event) {
                Some(Post::Reply { thread, parent }) => {
                    stated.insert(event.id, (parent, Some(thread), event.clone()));
                }
                Some(Post::LooseReply { parent, .. }) => {
                    stated.insert(event.id, (parent, None, event.clone()));
                }
                _ => {}
            }
        }

        // Decide which candidates belong to this thread. A reply with an `E`
        // tag belongs if it names this thread. A loose reply belongs if
        // following parents reaches this thread's first post.
        let mut members: HashSet<EventId> = HashSet::new();
        for (id, (_, thread, _)) in &stated {
            if *thread == Some(root.id) {
                members.insert(*id);
            }
        }
        for (id, (_, thread, _)) in &stated {
            if thread.is_none() && reaches_root(*id, root.id, &stated, &members) {
                members.insert(*id);
            }
        }

        let mut nodes: HashMap<EventId, Node> = HashMap::new();
        nodes.insert(
            root.id,
            Node {
                event: root.clone(),
                parent: None,
                children: Vec::new(),
                missing_parent: false,
            },
        );
        for id in &members {
            let (parent, _, event) = &stated[id];
            let known = *parent == root.id || members.contains(parent);
            nodes.insert(
                *id,
                Node {
                    event: event.clone(),
                    parent: Some(if known { *parent } else { root.id }),
                    children: Vec::new(),
                    missing_parent: !known,
                },
            );
        }

        // Guard against loops: every node must reach the root.
        let ids: Vec<EventId> = members.iter().copied().collect();
        for id in ids {
            if !climbs_to_root(id, root.id, &nodes) {
                let node = nodes.get_mut(&id).expect("member node exists");
                node.parent = Some(root.id);
                node.missing_parent = true;
            }
        }

        // Link children, ordered by created_at then id.
        let links: Vec<(EventId, EventId)> = nodes
            .values()
            .filter_map(|n| n.parent.map(|p| (p, n.event.id)))
            .collect();
        for (parent, child) in links {
            nodes
                .get_mut(&parent)
                .expect("parent node exists")
                .children
                .push(child);
        }
        let order: HashMap<EventId, (Timestamp, EventId)> = nodes
            .values()
            .map(|n| (n.event.id, (n.event.created_at, n.event.id)))
            .collect();
        for node in nodes.values_mut() {
            node.children.sort_by_key(|c| order[c]);
        }

        Self {
            root: root.id,
            nodes,
        }
    }

    pub fn get(&self, id: &EventId) -> Option<&Node> {
        self.nodes.get(id)
    }

    /// Number of posts, including the first one.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Walk the tree depth-first, with box-drawing prefixes for display.
    pub fn lines(&self) -> Vec<Line<'_>> {
        let mut out = Vec::new();
        let root = &self.nodes[&self.root];
        out.push(Line {
            node: root,
            depth: 0,
            prefix: String::new(),
            continuation: continuation("", root),
        });
        self.walk(root, 1, "", &mut out);
        out
    }

    fn walk<'a>(&'a self, node: &'a Node, depth: usize, indent: &str, out: &mut Vec<Line<'a>>) {
        let count = node.children.len();
        for (i, child_id) in node.children.iter().enumerate() {
            let last = i + 1 == count;
            let child = &self.nodes[child_id];
            let next = format!("{indent}{}", if last { "   " } else { "│  " });
            out.push(Line {
                node: child,
                depth,
                prefix: format!("{indent}{}", if last { "└─ " } else { "├─ " }),
                continuation: continuation(&next, child),
            });
            self.walk(child, depth + 1, &next, out);
        }
    }
}

/// The prefix for lines under a post whose replies are indented by `indent`.
fn continuation(indent: &str, node: &Node) -> String {
    let down = if node.children.is_empty() {
        "   "
    } else {
        "│  "
    };
    format!("{indent}{down}")
}

fn reaches_root(
    start: EventId,
    root: EventId,
    stated: &HashMap<EventId, (EventId, Option<EventId>, Event)>,
    members: &HashSet<EventId>,
) -> bool {
    let mut current = start;
    for _ in 0..MAX_DEPTH {
        let Some((parent, _, _)) = stated.get(&current) else {
            return false;
        };
        if *parent == root || members.contains(parent) {
            return true;
        }
        current = *parent;
    }
    false
}

fn climbs_to_root(start: EventId, root: EventId, nodes: &HashMap<EventId, Node>) -> bool {
    let mut current = start;
    for _ in 0..MAX_DEPTH {
        match nodes.get(&current).and_then(|n| n.parent) {
            Some(p) if p == root => return true,
            Some(p) => current = p,
            None => return current == root,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::GroupName;
    use crate::post::{reply, thread};

    fn at(builder: EventBuilder, keys: &Keys, secs: u64) -> Event {
        builder
            .custom_created_at(Timestamp::from(secs))
            .finalize(keys)
            .unwrap()
    }

    struct Fixture {
        root: Event,
        a: Event,
        b: Event,
        a1: Event,
        a1x: Event,
    }

    /// root
    /// ├─ a        (t=20)
    /// │  └─ a1    (t=30)
    /// │     └─ a1x (t=40)
    /// └─ b        (t=25)
    fn fixture() -> Fixture {
        let k = Keys::generate();
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        let root = at(thread(&g, "Subject", "root"), &k, 10);
        let a = at(reply(&root, &root, "a", None, None).unwrap(), &k, 20);
        let b = at(reply(&root, &root, "b", None, None).unwrap(), &k, 25);
        let a1 = at(reply(&root, &a, "a1", None, None).unwrap(), &k, 30);
        let a1x = at(reply(&root, &a1, "a1x", None, None).unwrap(), &k, 40);
        Fixture {
            root,
            a,
            b,
            a1,
            a1x,
        }
    }

    fn shape(tree: &ThreadTree) -> Vec<String> {
        tree.lines()
            .iter()
            .map(|l| {
                let mark = if l.node.missing_parent {
                    " (missing parent)"
                } else {
                    ""
                };
                format!("{}{}{}", l.prefix, l.node.event.content, mark)
            })
            .collect()
    }

    #[test]
    fn builds_nested_tree_in_order() {
        let f = fixture();
        // Out of order, with duplicates and an unrelated event.
        let other = at(
            EventBuilder::new(Kind::TextNote, "noise"),
            &Keys::generate(),
            5,
        );
        let events = [&f.a1x, &f.b, &f.a1, &f.a, &f.b, &other, &f.root];
        let tree = ThreadTree::build(&f.root, events);
        assert_eq!(tree.len(), 5);
        assert_eq!(
            shape(&tree),
            ["root", "├─ a", "│  └─ a1", "│     └─ a1x", "└─ b"]
        );
    }

    #[test]
    fn continuation_keeps_vertical_lines_going() {
        let f = fixture();
        let tree = ThreadTree::build(&f.root, [&f.a, &f.b, &f.a1, &f.a1x]);
        let rows: Vec<(String, String)> = tree
            .lines()
            .iter()
            .map(|l| (l.prefix.clone(), l.continuation.clone()))
            .collect();
        let expected = [
            ("", "│  "),
            ("├─ ", "│  │  "),
            ("│  └─ ", "│     │  "),
            ("│     └─ ", "│           "),
            ("└─ ", "      "),
        ];
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect();
        assert_eq!(rows, expected);
    }

    #[test]
    fn missing_parent_goes_under_root_until_it_arrives() {
        let f = fixture();
        let tree = ThreadTree::build(&f.root, [&f.a, &f.a1x, &f.b]);
        assert_eq!(
            shape(&tree),
            ["root", "├─ a", "├─ b", "└─ a1x (missing parent)"]
        );

        let tree = ThreadTree::build(&f.root, [&f.a, &f.a1x, &f.b, &f.a1]);
        assert_eq!(
            shape(&tree),
            ["root", "├─ a", "│  └─ a1", "│     └─ a1x", "└─ b"]
        );
    }

    #[test]
    fn ignores_replies_to_other_threads() {
        let f = fixture();
        let k = Keys::generate();
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        let other_root = at(thread(&g, "Other", "other"), &k, 11);
        let stray = at(
            reply(&other_root, &other_root, "stray", None, None).unwrap(),
            &k,
            50,
        );
        let tree = ThreadTree::build(&f.root, [&f.a, &stray]);
        assert_eq!(shape(&tree), ["root", "└─ a"]);
    }

    #[test]
    fn places_strict_nip22_replies_by_following_parents() {
        let f = fixture();
        let k = Keys::generate();
        let loose = |parent: &Event, text: &str, secs| {
            at(
                EventBuilder::new(Kind::Comment, text).tags([
                    Tag::parse(["I", "#comp.lang.lisp"]).unwrap(),
                    Tag::parse(["K", "#"]).unwrap(),
                    Tag::parse(["e", &parent.id.to_hex()]).unwrap(),
                    Tag::parse(["k", "1111"]).unwrap(),
                ]),
                &k,
                secs,
            )
        };
        let l1 = loose(&f.b, "loose under b", 60);
        let l2 = loose(&l1, "loose under loose", 70);
        let orphan = loose(&f.a1x, "parent never fetched", 80);
        let tree = ThreadTree::build(&f.root, [&f.a, &f.b, &l2, &l1, &orphan]);
        assert_eq!(
            shape(&tree),
            [
                "root",
                "├─ a",
                "└─ b",
                "   └─ loose under b",
                "      └─ loose under loose"
            ]
        );
    }
}
