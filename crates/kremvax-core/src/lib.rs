//! Kremvax protocol rules, as described in `docs/spec.md`.
//!
//! This crate has no networking. It knows how to build threads and replies,
//! how to read events written by other clients, and how to arrange a
//! thread's posts into a tree.

pub mod activity;
pub mod group;
pub mod hierarchy;
pub mod post;
pub mod tree;

pub use activity::{Activity, activity, index_group};
pub use group::{GroupName, GroupNameError};
pub use hierarchy::{GroupNode, hierarchy};
pub use post::{Post, ReplyError, classify, display_subject, reply, subject_tag, thread};
pub use tree::{Line, Node, ThreadTree};
