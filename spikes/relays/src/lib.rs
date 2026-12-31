//! An experiment: which of the user's relays have the posts Kremvax holds?
//!
//! - [`local`] reads the posts, groups and relays from Kremvax's files.
//! - [`ask`] asks one relay which of the posts it has. It never sends one.
//! - [`results`] keeps the answers, in a file of its own.
//! - [`report`] puts them into words.
//!
//! The first two know nothing about how the answers are shown, so that
//! they could move into `kremvax-client`.

pub mod ask;
pub mod local;
pub mod report;
pub mod results;
