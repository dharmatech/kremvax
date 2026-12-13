//! A large sample thread for comparing GUI frameworks.
//!
//! The thread is built from real, signed Kremvax events using
//! `kremvax-core`, then flattened into display order. The text is the same
//! on every run; ids and keys differ.

use std::collections::HashMap;
use std::path::Path;

use kremvax_core::{GroupName, ThreadTree, display_subject, reply, subject_tag, thread};
use nostr::prelude::*;

/// One post, in depth-first display order.
#[derive(Debug, Clone)]
pub struct SamplePost {
    pub author: &'static str,
    /// Seconds since the thread started.
    pub age_secs: u64,
    pub depth: usize,
    /// Subject, only when it differs from the thread's.
    pub subject: Option<String>,
    /// Markdown body.
    pub body: String,
    /// Number of posts below this one. In display order they are the next
    /// `descendants` entries, so collapsing hides exactly that range.
    pub descendants: usize,
    pub missing_parent: bool,
}

#[derive(Debug, Clone)]
pub struct SampleThread {
    pub group: String,
    pub subject: String,
    pub posts: Vec<SamplePost>,
}

pub const AUTHORS: [&str; 6] = ["alice", "bob", "carol", "dave", "erin", "frank"];

/// Small deterministic random number generator.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn body(i: usize, image_uri: &str) -> String {
    match i % 9 {
        0 => format!(
            "I'd start with **plain functions**. A macro is worth it only when you need to control *evaluation order*.\n\n\
             Here's how relays and readers fit together:\n\n![diagram]({image_uri})"
        ),
        1 => "> Do you test macros by expanding them?\n\nYes, with `macroexpand-1` in the REPL. It catches most mistakes before they spread.".into(),
        2 => "A small example:\n\n```lisp\n(defmacro with-timing (&body body)\n  `(let ((start (get-internal-real-time)))\n     (prog1 (progn ,@body)\n       (format t \"~a ms~%\" (- (get-internal-real-time) start)))))\n```\n\nThe backquote does most of the work.".into(),
        3 => "Hygiene matters more than people admit. Three things to check:\n\n- variable capture\n- multiple evaluation\n- order of evaluation".into(),
        4 => "Agreed.".into(),
        5 => "This reminds me of an old Usenet thread on comp.lang.lisp. The same arguments, twenty years apart, and nobody has fully settled them. \
              Some people prefer functions everywhere and treat macros as a last resort; others build whole languages out of macros and never look back. \
              Both camps write good code, which suggests the real question is taste and team habits more than correctness."
            .into(),
        6 => "See the [Common Lisp HyperSpec](http://www.lispworks.com/documentation/HyperSpec/Front/) for the details on `defmacro`.".into(),
        7 => "Not sure I follow. Could you give a concrete case where a function *can't* do the job?".into(),
        _ => "Good point. I changed my mind on this after reading *On Lisp*.".into(),
    }
}

/// Build a thread with `replies` replies. `image` is a local image file
/// referenced from some of the posts.
pub fn build(replies: usize, image: &Path) -> SampleThread {
    let image_uri = format!("file://{}", image.display());
    let keys: Vec<Keys> = AUTHORS.iter().map(|_| Keys::generate()).collect();
    let names: HashMap<PublicKey, &'static str> = keys
        .iter()
        .zip(AUTHORS)
        .map(|(k, n)| (k.public_key(), n))
        .collect();

    let group = GroupName::parse("comp.lang.lisp").expect("valid group");
    let start = 1_765_000_000u64;
    let sign = |b: EventBuilder, author: usize, at: u64| -> Event {
        b.custom_created_at(Timestamp::from(at))
            .finalize(&keys[author])
            .expect("sign")
    };

    let root = sign(
        thread(
            &group,
            "Macros vs. functions for DSLs",
            "When you build a small DSL, do you reach for **macros** or plain *functions*? I keep going back and forth.",
        ),
        0,
        start,
    );

    let mut rng = Lcg(42);
    let mut events: Vec<Event> = vec![root.clone()];
    let mut depth: Vec<usize> = vec![0];
    for i in 0..replies {
        // Prefer recent posts as parents, so branches grow deep.
        let window = events.len().min(12);
        let mut parent_index = events.len() - 1 - rng.below(window);
        if rng.below(5) == 0 {
            parent_index = rng.below(events.len());
        }
        if depth[parent_index] >= 10 {
            parent_index = 0;
        }
        let parent = events[parent_index].clone();
        let subject = (i % 37 == 5).then_some("Hygiene (was: Macros vs. functions)");
        let ev = sign(
            reply(&root, &parent, &body(i, &image_uri), subject, None).expect("reply"),
            1 + rng.below(AUTHORS.len() - 1),
            start + 60 * (i as u64 + 1),
        );
        depth.push(depth[parent_index] + 1);
        events.push(ev);
    }

    let tree = ThreadTree::build(&root, events.iter());
    let lines = tree.lines();

    // Count descendants for collapsing.
    fn count(tree: &ThreadTree, id: &EventId, out: &mut HashMap<EventId, usize>) -> usize {
        let node = tree.get(id).expect("node");
        let mut n = 0;
        for child in &node.children {
            n += 1 + count(tree, child, out);
        }
        out.insert(*id, n);
        n
    }
    let mut descendants = HashMap::new();
    count(&tree, &tree.root, &mut descendants);

    let thread_subject = subject_tag(&root).map(str::to_string);
    let posts = lines
        .iter()
        .map(|line| {
            let ev = &line.node.event;
            let subject = subject_tag(ev).map(str::to_string);
            SamplePost {
                author: names.get(&ev.pubkey).copied().unwrap_or("?"),
                age_secs: ev.created_at.as_secs() - start,
                depth: line.depth,
                subject: if line.depth > 0 && subject != thread_subject {
                    subject
                } else {
                    None
                },
                body: ev.content.clone(),
                descendants: descendants[&ev.id],
                missing_parent: line.node.missing_parent,
            }
        })
        .collect();

    SampleThread {
        group: group.to_string(),
        subject: display_subject(&root),
        posts,
    }
}

/// Short relative time such as "3h" or "2d".
pub fn age_label(age_secs: u64) -> String {
    match age_secs {
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_consistent_tree() {
        let t = build(300, Path::new("/tmp/x.png"));
        assert_eq!(t.posts.len(), 301);
        assert_eq!(t.posts[0].depth, 0);
        assert_eq!(t.posts[0].descendants, 300);
        assert!(t.posts.iter().any(|p| p.depth >= 5));
        assert!(t.posts.iter().all(|p| !p.missing_parent));
        // Each post's descendants are exactly the following deeper posts.
        for (i, p) in t.posts.iter().enumerate() {
            let deeper = t.posts[i + 1..]
                .iter()
                .take_while(|q| q.depth > p.depth)
                .count();
            assert_eq!(deeper, p.descendants);
        }
    }
}
