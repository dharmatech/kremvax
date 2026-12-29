//! Group names (spec section 3).

use std::fmt;

/// Longest allowed group name, in bytes. With the `#` in front, the
/// identifier fits in 100 characters, the longest tag value some relays
/// index (khatru's LMDB and Badger stores).
pub const MAX_NAME_LEN: usize = 99;

/// A valid, normalized group name such as `comp.lang.lisp`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupName(String);

/// Why a group name was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupNameError {
    Empty,
    TooLong,
    EmptyComponent,
    BadStart(String),
    BadCharacter(char),
}

impl fmt::Display for GroupNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "group name is empty"),
            Self::TooLong => write!(f, "group name is longer than {MAX_NAME_LEN} bytes"),
            Self::EmptyComponent => write!(f, "group name has an empty component"),
            Self::BadStart(c) => {
                write!(f, "component {c:?} must start with a letter or digit")
            }
            Self::BadCharacter(c) => write!(f, "character {c:?} is not allowed"),
        }
    }
}

impl std::error::Error for GroupNameError {}

impl GroupName {
    /// Normalize (trim, lowercase) and validate a group name.
    pub fn parse(input: &str) -> Result<Self, GroupNameError> {
        let name = input.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(GroupNameError::Empty);
        }
        if name.len() > MAX_NAME_LEN {
            return Err(GroupNameError::TooLong);
        }
        for component in name.split('.') {
            let mut chars = component.chars();
            let Some(first) = chars.next() else {
                return Err(GroupNameError::EmptyComponent);
            };
            if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
                if is_name_char(first) {
                    return Err(GroupNameError::BadStart(component.to_string()));
                }
                return Err(GroupNameError::BadCharacter(first));
            }
            if let Some(bad) = chars.find(|c| !is_name_char(*c)) {
                return Err(GroupNameError::BadCharacter(bad));
            }
        }
        Ok(Self(name))
    }

    /// Parse a NIP-73 hashtag identifier such as `#comp.lang.lisp`.
    /// Returns `None` if it is not a valid group identifier.
    pub fn from_identifier(identifier: &str) -> Option<Self> {
        let name = identifier.strip_prefix('#')?;
        // Identifiers on the wire must already be normalized.
        let group = Self::parse(name).ok()?;
        (group.0 == name).then_some(group)
    }

    /// The NIP-73 identifier used in `I` and `i` tags.
    pub fn identifier(&self) -> String {
        format!("#{}", self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The parent group, if any: `comp.lang` for `comp.lang.lisp`.
    pub fn parent(&self) -> Option<Self> {
        self.0
            .rsplit_once('.')
            .map(|(parent, _)| Self(parent.to_string()))
    }

    /// Whether this is a top-level name: one word, such as `comp`. In
    /// Kremvax those are only headings for the groups under them; in other
    /// Nostr clients each is a group of its own, the hashtag `#comp` (spec
    /// section 3.3).
    pub fn is_top_level(&self) -> bool {
        !self.0.contains('.')
    }

    /// Whether this group is `prefix` or a group under it: `comp.lang.lisp`
    /// is within `comp` and `comp.lang`, but not within `com`.
    pub fn is_within(&self, prefix: &GroupName) -> bool {
        self.0
            .strip_prefix(&prefix.0)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }

    /// The first component: `comp` for `comp.lang.lisp`.
    pub fn top(&self) -> Self {
        match self.0.split_once('.') {
            Some((top, _)) => Self(top.to_string()),
            None => self.clone(),
        }
    }

    /// This group and all its ancestors, outermost first:
    /// `comp`, `comp.lang`, `comp.lang.lisp`.
    pub fn lineage(&self) -> Vec<Self> {
        let mut out = Vec::new();
        let mut end = 0;
        for (i, c) in self.0.char_indices() {
            if c == '.' {
                out.push(Self(self.0[..i].to_string()));
            }
            end = i + c.len_utf8();
        }
        out.push(Self(self.0[..end].to_string()));
        out
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '_')
}

impl fmt::Display for GroupName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_accepts_valid_names() {
        for (input, expected) in [
            ("comp.lang.lisp", "comp.lang.lisp"),
            ("  Comp.Lang.C++ ", "comp.lang.c++"),
            ("sci.math.lean", "sci.math.lean"),
            ("rec", "rec"),
            ("alt.foo_bar-2", "alt.foo_bar-2"),
            ("9front", "9front"),
        ] {
            assert_eq!(GroupName::parse(input).unwrap().as_str(), expected);
        }
    }

    #[test]
    fn rejects_invalid_names() {
        assert_eq!(GroupName::parse("  "), Err(GroupNameError::Empty));
        assert_eq!(
            GroupName::parse("comp..lisp"),
            Err(GroupNameError::EmptyComponent)
        );
        assert_eq!(
            GroupName::parse(".comp"),
            Err(GroupNameError::EmptyComponent)
        );
        assert_eq!(
            GroupName::parse("comp."),
            Err(GroupNameError::EmptyComponent)
        );
        assert!(matches!(
            GroupName::parse("comp.-x"),
            Err(GroupNameError::BadStart(_))
        ));
        assert_eq!(
            GroupName::parse("comp lang"),
            Err(GroupNameError::BadCharacter(' '))
        );
        assert_eq!(
            GroupName::parse("café"),
            Err(GroupNameError::BadCharacter('é'))
        );
        assert!(GroupName::parse(&"a".repeat(99)).is_ok());
        assert_eq!(
            GroupName::parse(&"a".repeat(100)),
            Err(GroupNameError::TooLong)
        );
    }

    #[test]
    fn identifiers_round_trip_and_must_be_normalized() {
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        assert_eq!(g.identifier(), "#comp.lang.lisp");
        assert_eq!(GroupName::from_identifier("#comp.lang.lisp"), Some(g));
        assert_eq!(GroupName::from_identifier("comp.lang.lisp"), None);
        assert_eq!(GroupName::from_identifier("#Comp.Lang"), None);
        assert_eq!(GroupName::from_identifier("#bad..name"), None);
    }

    #[test]
    fn lineage_and_parent() {
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        let names: Vec<_> = g.lineage().iter().map(|g| g.to_string()).collect();
        assert_eq!(names, ["comp", "comp.lang", "comp.lang.lisp"]);
        assert_eq!(g.parent().unwrap().as_str(), "comp.lang");
        assert_eq!(GroupName::parse("comp").unwrap().parent(), None);
        assert!(!g.is_top_level());
        assert!(!g.parent().unwrap().is_top_level());
        assert!(g.top().is_top_level());
        assert_eq!(g.top().as_str(), "comp");
        assert_eq!(g.parent().unwrap().parent().unwrap().top().as_str(), "comp");
    }

    #[test]
    fn within_a_prefix() {
        let g = GroupName::parse("comp.lang.lisp").unwrap();
        for (prefix, expected) in [
            ("comp", true),
            ("comp.lang", true),
            ("comp.lang.lisp", true),
            ("com", false),
            ("comp.lang.l", false),
            ("comp.lang.lisp.cl", false),
            ("rec", false),
        ] {
            let p = GroupName::parse(prefix).unwrap();
            assert_eq!(g.is_within(&p), expected, "{prefix}");
        }
    }
}
