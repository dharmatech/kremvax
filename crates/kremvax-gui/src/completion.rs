//! Completing an `@word` in the compose form: whom to list under it, and
//! when. No drawing here; [`crate::compose`] draws the list and sends the
//! keys.
//!
//! The library says who can be mentioned ([`Mentionable`]) and which
//! `@word` is being typed ([`kremvax_client::typing`]).

use std::ops::Range;

use kremvax_client::{Author, Mentionable};

#[derive(Default)]
pub struct Completion {
    /// Everyone who can be mentioned by name, nearest first.
    people: Vec<Mentionable>,
    /// The text when it was last looked at, to tell an edit from a move of
    /// the caret.
    seen: Option<String>,
    list: Option<List>,
    /// Where the `@` is whose list Escape closed.
    dismissed: Option<usize>,
}

/// The people an `@word` could mean. Never empty.
struct List {
    /// Where the `@word` is.
    word: Range<usize>,
    /// Indexes into [`Completion::people`].
    people: Vec<usize>,
    /// Which of `people` Enter picks.
    selected: usize,
}

impl Completion {
    /// Who can be mentioned, nearest first. The next
    /// [`Completion::text_changed`] counts as an edit, to list the matches
    /// of an `@word` typed before this was known.
    pub fn set_people(&mut self, people: Vec<Mentionable>) {
        self.people = people;
        self.list = None;
        self.seen = None;
    }

    #[cfg(test)]
    pub fn knows_people(&self) -> bool {
        !self.people.is_empty()
    }

    /// Look at the text again, after an edit or a move of the caret.
    /// `selection` is what is selected in it, empty for just the caret.
    /// Returns whether it was an edit.
    pub fn text_changed(&mut self, text: &str, selection: &Range<usize>) -> bool {
        let edited = self.seen.as_deref() != Some(text);
        if edited {
            self.seen = Some(text.to_string());
        }
        let caret = selection.is_empty().then_some(selection.end);
        // Escape holds until the caret leaves the word.
        self.dismissed = self.dismissed.filter(|&at| {
            caret
                .and_then(|caret| text.get(at..caret))
                .is_some_and(|word| word.starts_with('@') && !word.contains(char::is_whitespace))
        });
        let old = self.list.take();
        self.list = caret
            .and_then(|caret| kremvax_client::typing(text, caret))
            .filter(|(word, _)| {
                // Moving the caret into a word doesn't bring up its list,
                // which would take the arrow keys from whoever is moving
                // through the text.
                let listed = old.as_ref().is_some_and(|o| o.word.start == word.start);
                (edited || listed) && self.dismissed != Some(word.start)
            })
            .and_then(|(word, typed)| {
                let people: Vec<usize> = (0..self.people.len())
                    .filter(|&i| self.people[i].matches(typed))
                    .collect();
                let selected = old
                    .filter(|o| o.word.start == word.start && o.people == people)
                    .map_or(0, |o| o.selected);
                (!people.is_empty()).then_some(List {
                    word,
                    people,
                    selected,
                })
            });
        edited
    }

    /// Where the `@word` is that has a list, if one does.
    pub fn word(&self) -> Option<Range<usize>> {
        self.list.as_ref().map(|l| l.word.clone())
    }

    /// How many people are listed: 0 when there is no list.
    pub fn len(&self) -> usize {
        self.list.as_ref().map_or(0, |l| l.people.len())
    }

    /// The `n`th person listed.
    pub fn person(&self, n: usize) -> Option<&Author> {
        let i = *self.list.as_ref()?.people.get(n)?;
        Some(&self.people[i].author)
    }

    /// Which person listed Enter picks.
    pub fn selected(&self) -> Option<usize> {
        self.list.as_ref().map(|l| l.selected)
    }

    /// Select the `n`th person listed. Returns whether that is a change.
    pub fn select(&mut self, n: usize) -> bool {
        match &mut self.list {
            Some(list) if list.selected != n && n < list.people.len() => {
                list.selected = n;
                true
            }
            _ => false,
        }
    }

    /// Select the person `by` rows down, wrapping round. Returns which, or
    /// `None` without a list.
    pub fn step(&mut self, by: isize) -> Option<usize> {
        let list = self.list.as_mut()?;
        let len = list.people.len() as isize;
        list.selected = (list.selected as isize + by).rem_euclid(len) as usize;
        Some(list.selected)
    }

    /// Pick the `n`th person listed, which closes the list. Returns them,
    /// and the `@word` they go in place of.
    pub fn pick(&mut self, n: usize) -> Option<(Range<usize>, Author)> {
        let author = self.person(n)?.clone();
        self.list.take().map(|list| (list.word, author))
    }

    /// Close the list until the next edit. Returns whether there was one.
    pub fn close(&mut self) -> bool {
        self.list.take().is_some()
    }

    /// Close the list until the caret leaves the word. Returns whether
    /// there was one.
    pub fn dismiss(&mut self) -> bool {
        match self.list.take() {
            Some(list) => {
                self.dismissed = Some(list.word.start);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Completion;
    use kremvax_client::nostr_sdk::prelude::Keys;
    use kremvax_client::{Author, Mentionable};

    fn completion(names: &[&str]) -> Completion {
        let mut c = Completion::default();
        c.set_people(
            names
                .iter()
                .map(|name| {
                    let author = Author {
                        name: name.to_string(),
                        trusted: true,
                        ..Author::new(Keys::generate().public_key(), None)
                    };
                    Mentionable::new(author, [*name])
                })
                .collect(),
        );
        c
    }

    /// Show `c` a text with the caret at `|`, and return whom it lists.
    fn look(c: &mut Completion, marked: &str) -> Vec<String> {
        let caret = marked.find('|').expect("a caret");
        c.text_changed(&marked.replacen('|', "", 1), &(caret..caret));
        listed(c)
    }

    fn listed(c: &Completion) -> Vec<String> {
        (0..c.len())
            .map(|n| c.person(n).unwrap().name.clone())
            .collect()
    }

    #[test]
    fn typing_a_name_lists_whom_it_could_mean_nearest_first() {
        let mut c = completion(&["nooga", "Alan Kay", "Ken Thompson"]);
        assert!(look(&mut c, "Hi @|").is_empty(), "not before a letter");
        assert_eq!(look(&mut c, "Hi @k|"), ["Alan Kay", "Ken Thompson"]);
        assert_eq!(c.word(), Some(3..5));
        assert_eq!(look(&mut c, "Hi @ke|"), ["Ken Thompson"]);
        assert!(look(&mut c, "Hi @kex|").is_empty(), "nobody");
        assert_eq!(look(&mut c, "Hi @KAY|"), ["Alan Kay"]);
        assert!(look(&mut c, "Hi @KAY |").is_empty(), "past the word");
    }

    #[test]
    fn moving_the_caret_opens_no_list_but_keeps_an_open_one() {
        let mut c = completion(&["nooga"]);
        assert_eq!(look(&mut c, "Hi @noo|"), ["nooga"]);
        assert_eq!(look(&mut c, "Hi @no|o"), ["nooga"], "in the word");
        assert!(look(&mut c, "H|i @noo").is_empty(), "out of it");
        assert!(look(&mut c, "Hi @noo|").is_empty(), "back into it");
        assert_eq!(look(&mut c, "Hi @noog|"), ["nooga"], "typing again");
        // Selecting some of the word closes the list.
        c.text_changed("Hi @noog", &(4..8));
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn escape_holds_for_its_word_only() {
        let mut c = completion(&["nooga"]);
        assert!(!c.dismiss(), "no list yet");
        look(&mut c, "@no|");
        assert!(c.dismiss());
        assert!(look(&mut c, "@noo|").is_empty());
        assert!(look(&mut c, "@|").is_empty());
        assert!(look(&mut c, "@n|").is_empty(), "the same @");
        assert_eq!(look(&mut c, "@n @n|"), ["nooga"], "another @");
        // Deleting the @ and typing it again starts afresh.
        assert!(c.dismiss());
        look(&mut c, "@n |");
        assert_eq!(look(&mut c, "@n @n|"), ["nooga"]);
        // Closing it another way lasts only until the next letter.
        assert!(c.close());
        assert_eq!(look(&mut c, "@n @no|"), ["nooga"]);
    }

    #[test]
    fn choosing_wraps_round_and_starts_over_when_the_matches_change() {
        let mut c = completion(&["Alan Kay", "Ken Thompson", "Kathleen Booth"]);
        assert_eq!(c.step(1), None, "no list yet");
        look(&mut c, "@k|");
        assert_eq!(c.selected(), Some(0));
        assert_eq!(c.step(-1), Some(2));
        assert_eq!(c.step(1), Some(0));
        assert!(c.select(1));
        assert!(!c.select(1), "already");
        assert!(!c.select(3), "nobody there");
        look(&mut c, "@ka|");
        assert_eq!(c.selected(), Some(0));
        assert_eq!(listed(&c), ["Alan Kay", "Kathleen Booth"]);
    }

    #[test]
    fn picking_says_whom_and_where_and_closes_the_list() {
        // Two people with one name: the one picked is the one returned.
        let mut c = completion(&["nooga", "nooga"]);
        look(&mut c, "Hi @no|og, you");
        let second = c.person(1).unwrap().pubkey;
        let (word, author) = c.pick(1).unwrap();
        assert_eq!(word, 3..8, "the whole word, not just what is typed");
        assert_eq!(author.pubkey, second);
        assert_eq!(c.len(), 0);
        assert!(c.pick(0).is_none());
    }

    #[test]
    fn people_found_after_a_word_was_typed_are_listed() {
        let mut c = Completion::default();
        assert!(look(&mut c, "@no|").is_empty());
        let mut other = completion(&["nooga"]);
        c.set_people(std::mem::take(&mut other.people));
        assert_eq!(look(&mut c, "@no|"), ["nooga"]);
    }
}
