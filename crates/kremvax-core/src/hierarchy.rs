//! The tree of group names (spec section 3), built from the groups that
//! have posts: if `comp.lang.lisp` has posts, `comp` and `comp.lang` are
//! branches above it even when nobody posted there.

use std::collections::BTreeMap;

use crate::activity::Activity;
use crate::group::GroupName;

/// A name in the tree of groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupNode {
    pub group: GroupName,
    /// The group's own activity. `None` when the name is only a branch:
    /// it was not given to [`hierarchy`], only groups under it were.
    pub own: Option<Activity>,
    /// The group's activity together with that of every group under it.
    pub total: Activity,
    /// How many of the groups given to [`hierarchy`] are in this branch,
    /// this one included.
    pub groups: usize,
    /// The names one level down, in name order.
    pub children: Vec<GroupNode>,
}

impl GroupNode {
    /// The node for `group`, if it is this one or under it.
    pub fn find(&self, group: &GroupName) -> Option<&GroupNode> {
        if &self.group == group {
            return Some(self);
        }
        if !group.is_within(&self.group) {
            return None;
        }
        find(&self.children, group)
    }

    /// The node to show in this one's place. A name that is only a branch
    /// with one name under it adds nothing, so `rec`, `rec.music` and
    /// `rec.music.bach` show as `rec.music.bach` alone.
    pub fn compact(&self) -> &GroupNode {
        let mut node = self;
        while node.own.is_none() && node.children.len() == 1 {
            node = &node.children[0];
        }
        node
    }

    /// This node and every node under it, depth first.
    pub fn walk(&self) -> Vec<&GroupNode> {
        let mut out = vec![self];
        for child in &self.children {
            out.extend(child.walk());
        }
        out
    }
}

/// The node for `group` among `nodes` and the nodes under them.
pub fn find<'a>(nodes: &'a [GroupNode], group: &GroupName) -> Option<&'a GroupNode> {
    nodes.iter().find_map(|n| n.find(group))
}

/// The tree of `groups`, each given with its activity. Every ancestor of
/// a group is a branch above it, so `comp.lang.lisp` alone gives `comp`,
/// `comp.lang` and `comp.lang.lisp`. The top-level names come back in name
/// order, and so do the children of each node. A group given twice counts
/// once, with both activities added.
pub fn hierarchy(groups: impl IntoIterator<Item = (GroupName, Activity)>) -> Vec<GroupNode> {
    let mut names: BTreeMap<GroupName, Option<Activity>> = BTreeMap::new();
    for (group, activity) in groups {
        for ancestor in group.lineage() {
            names.entry(ancestor).or_default();
        }
        names
            .get_mut(&group)
            .expect("just added")
            .get_or_insert_with(Activity::default)
            .add(&activity);
    }

    // Siblings share their parent's name and a dot, so name order is the
    // order of their last components, whatever comes after them.
    let mut tops = Vec::new();
    let mut children: BTreeMap<GroupName, Vec<GroupName>> = BTreeMap::new();
    for group in names.keys() {
        match group.parent() {
            Some(parent) => children.entry(parent).or_default().push(group.clone()),
            None => tops.push(group.clone()),
        }
    }
    tops.into_iter()
        .map(|top| build(top, &mut names, &mut children))
        .collect()
}

fn build(
    group: GroupName,
    names: &mut BTreeMap<GroupName, Option<Activity>>,
    children: &mut BTreeMap<GroupName, Vec<GroupName>>,
) -> GroupNode {
    let own = names.remove(&group).flatten();
    let nodes: Vec<GroupNode> = children
        .remove(&group)
        .unwrap_or_default()
        .into_iter()
        .map(|child| build(child, names, children))
        .collect();
    let mut total = own.clone().unwrap_or_default();
    let mut groups = usize::from(own.is_some());
    for child in &nodes {
        total.add(&child.total);
        groups += child.groups;
    }
    GroupNode {
        group,
        own,
        total,
        groups,
        children: nodes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::*;

    fn name(s: &str) -> GroupName {
        GroupName::parse(s).unwrap()
    }

    fn posts(n: usize, recent: usize, authors: &[&Keys], last: u64) -> Activity {
        Activity {
            threads: 1,
            recent_threads: usize::from(recent > 0),
            posts: n,
            recent_posts: recent,
            authors: authors.iter().map(|k| k.public_key()).collect(),
            last_post_at: Some(Timestamp::from(last)),
            indexed: true,
        }
    }

    fn names(nodes: &[GroupNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.group.as_str()).collect()
    }

    #[test]
    fn branches_appear_above_groups_and_total_what_is_under_them() {
        let (alice, bob, carol) = (Keys::generate(), Keys::generate(), Keys::generate());
        let tree = hierarchy([
            (name("comp.lang.lisp"), posts(6, 4, &[&alice, &bob], 500)),
            (name("comp.lang"), posts(3, 0, &[&alice], 900)),
            (name("comp.os.plan9"), posts(2, 2, &[&carol], 300)),
            (name("rec.music.bach"), posts(1, 1, &[&bob], 100)),
        ]);
        assert_eq!(names(&tree), ["comp", "rec"]);

        let comp = &tree[0];
        assert_eq!(comp.own, None, "nobody posted to comp itself");
        assert_eq!(names(&comp.children), ["comp.lang", "comp.os"]);
        assert_eq!(comp.groups, 3);
        assert_eq!((comp.total.posts, comp.total.recent_posts), (11, 6));
        assert_eq!((comp.total.threads, comp.total.recent_threads), (3, 2));
        assert_eq!(comp.total.people(), 3, "alice counts once");
        assert_eq!(comp.total.last_post_at, Some(Timestamp::from(900)));

        let lang = &comp.children[0];
        assert_eq!(lang.own.as_ref().map(|a| a.posts), Some(3));
        assert_eq!(lang.total.posts, 9);
        assert_eq!(lang.groups, 2);
        assert_eq!(names(&lang.children), ["comp.lang.lisp"]);
        let lisp = &lang.children[0];
        assert!(lisp.children.is_empty());
        assert_eq!(lisp.groups, 1);
        assert_eq!(Some(&lisp.total), lisp.own.as_ref());

        let os = &comp.children[1];
        assert_eq!((os.own.as_ref(), os.groups), (None, 1));
        assert_eq!(names(&os.children), ["comp.os.plan9"]);

        // Shown compactly: branches with one name under them and nothing of
        // their own are skipped.
        assert_eq!(comp.compact().group.as_str(), "comp");
        assert_eq!(os.compact().group.as_str(), "comp.os.plan9");
        assert_eq!(tree[1].compact().group.as_str(), "rec.music.bach");
        assert_eq!(lang.compact().group.as_str(), "comp.lang", "it has posts");

        assert_eq!(
            tree.iter()
                .flat_map(|n| n.walk())
                .map(|n| n.group.as_str())
                .collect::<Vec<_>>(),
            [
                "comp",
                "comp.lang",
                "comp.lang.lisp",
                "comp.os",
                "comp.os.plan9",
                "rec",
                "rec.music",
                "rec.music.bach"
            ]
        );
    }

    #[test]
    fn a_group_with_no_posts_is_still_a_group() {
        // A subscribed group nobody has posted to yet.
        let tree = hierarchy([(name("comp.lang.forth"), Activity::default())]);
        let forth = find(&tree, &name("comp.lang.forth")).unwrap();
        assert_eq!(forth.own, Some(Activity::default()));
        assert_eq!(tree[0].groups, 1);
        assert_eq!(tree[0].total, Activity::default());
    }

    #[test]
    fn siblings_are_in_order_of_their_last_component() {
        // In plain name order `comp.lang-x` comes between `comp.lang` and
        // `comp.lang.lisp`.
        let tree = hierarchy(
            ["comp.lang.lisp", "comp.lang-x", "comp.lang", "comp.l"]
                .map(|n| (name(n), Activity::default())),
        );
        assert_eq!(
            names(&tree[0].children),
            ["comp.l", "comp.lang", "comp.lang-x"]
        );
        assert_eq!(names(&tree[0].children[1].children), ["comp.lang.lisp"]);
        assert!(tree[0].children[2].children.is_empty());
    }

    #[test]
    fn find_looks_only_where_a_group_can_be() {
        let tree = hierarchy(
            ["comp.lang.lisp", "comp.os.plan9", "sci.math"].map(|n| (name(n), Activity::default())),
        );
        for group in ["comp", "comp.lang", "comp.os.plan9", "sci.math"] {
            assert_eq!(
                find(&tree, &name(group)).map(|n| n.group.as_str()),
                Some(group)
            );
        }
        for missing in ["co", "comp.lang.rust", "sci.math.lean", "rec"] {
            assert!(find(&tree, &name(missing)).is_none(), "{missing}");
        }
        let a = Activity::default();
        assert_eq!(hierarchy([(name("x"), a.clone()), (name("x"), a)]).len(), 1);
    }
}
