//! A post as the signed Nostr event it is, for people who want to see what
//! relays carry.
//!
//! Both ways of writing it hold the same values, so either can be read back
//! and its signature checked. In both, the characters that could mislead
//! whoever looks at it ([`text::is_control`]) are written as JSON escapes,
//! such as `\u202e`.

use std::fmt::Write as _;

use kremvax_core::classify;
use nostr_sdk::prelude::*;

use crate::error::{Error, Result};
use crate::{Kremvax, text, view};

impl Kremvax {
    /// The signed event of a post stored here. Not of one its author
    /// deleted: that is the error [`Error::Deleted`].
    pub async fn raw(&self, post: &EventId) -> Result<Event> {
        let short = view::short_id(post);
        let Some(event) = self.store.event(post).await? else {
            return Err(Error::NotFound(short));
        };
        if classify(&event).is_none() {
            return Err(Error::NotAPost(short));
        }
        if !self.deleted_among(&[&event]).await?.is_empty() {
            return Err(Error::Deleted(short));
        }
        Ok(event)
    }
}

/// The event on one line, as relays and other Nostr programs take it.
pub fn line(event: &Event) -> String {
    escape(&event.as_json())
}

/// The event for people to read: a line for each field, and for each tag.
/// General JSON formatters give every value in a tag a line of its own,
/// which hides what belongs together.
pub fn formatted(event: &Event) -> String {
    let mut out = String::from("{\n");
    let _ = writeln!(out, "  \"id\": {},", quoted(&event.id.to_hex()));
    let _ = writeln!(out, "  \"pubkey\": {},", quoted(&event.pubkey.to_hex()));
    let _ = writeln!(out, "  \"created_at\": {},", event.created_at.as_secs());
    let _ = writeln!(out, "  \"kind\": {},", event.kind.as_u16());
    let tags: Vec<String> = event
        .tags
        .iter()
        .map(|tag| {
            let values: Vec<String> = tag.as_slice().iter().map(|v| quoted(v)).collect();
            format!("    [{}]", values.join(", "))
        })
        .collect();
    if tags.is_empty() {
        out.push_str("  \"tags\": [],\n");
    } else {
        let _ = writeln!(out, "  \"tags\": [\n{}\n  ],", tags.join(",\n"));
    }
    let _ = writeln!(out, "  \"content\": {},", quoted(&event.content));
    let _ = write!(out, "  \"sig\": {}\n}}", quoted(&event.sig.to_string()));
    out
}

/// `text` as a JSON string.
fn quoted(text: &str) -> String {
    escape(&serde_json::Value::from(text).to_string())
}

/// Write the control characters JSON lets through as escapes. In `json`,
/// which has no line breaks, they can only be inside strings.
fn escape(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if text::is_control(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(content: &str, tags: &[&[&str]]) -> Event {
        EventBuilder::new(Kind::Comment, content)
            .tags(tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap()))
            .custom_created_at(Timestamp::from(1_797_000_000))
            .finalize(&Keys::generate())
            .unwrap()
    }

    #[test]
    fn a_tag_is_one_line() {
        let event = post(
            "Say \"hi\"\n\\o/ ```",
            &[&["I", "#comp.lang.lisp"], &["subject", "Macros, \"again\""]],
        );
        assert_eq!(
            formatted(&event),
            format!(
                r##"{{
  "id": "{}",
  "pubkey": "{}",
  "created_at": 1797000000,
  "kind": 1111,
  "tags": [
    ["I", "#comp.lang.lisp"],
    ["subject", "Macros, \"again\""]
  ],
  "content": "Say \"hi\"\n\\o/ ```",
  "sig": "{}"
}}"##,
                event.id, event.pubkey, event.sig
            )
        );
        assert!(formatted(&post("x", &[])).contains("\n  \"tags\": [],\n"));
    }

    #[test]
    fn both_ways_hold_the_same_event() {
        let odd = "tab\t é 日本 🦀 \u{7f}\u{9b}31m \u{202e}desrever\u{2066} \u{1b}[0m\r\n end";
        let event = post(odd, &[&["t", "a\u{200f}b"], &["e"]]);
        assert!(!line(&event).contains('\n'));
        for json in [line(&event), formatted(&event)] {
            let back = Event::from_json(&json).unwrap();
            assert_eq!(back, event);
            back.verify().unwrap();
            // Nothing is left that could move a cursor or reorder a line.
            assert!(!json.replace('\n', "").contains(text::is_control), "{json}");
            assert!(json.contains(r"\u202edesrever\u2066"), "{json}");
            assert!(json.contains("é 日本 🦀"), "{json}");
        }
        // Without such characters, it is the JSON every Nostr program writes.
        let event = post("Plain\ntext", &[&["t", "comp"]]);
        assert_eq!(line(&event), event.as_json());
    }
}
