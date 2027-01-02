//! Post bodies (spec section 4.4).
//!
//! A body is plain text that follows a few long-standing conventions:
//! blank lines between paragraphs, `>` at the start of quoted lines,
//! lists whose items start with `-`, `*` or a number, `*emphasis*`,
//! `**strong**`, `` `code` ``, code blocks fenced with three backticks,
//! bare URLs, mentions: `nostr:npub1…` and `nostr:nprofile1…` links naming
//! a person, and links to other posts: `nostr:nevent1…` and `nostr:note1…`
//! (NIP-21, NIP-27). [`parse`] finds exactly those and nothing else: a line
//! starting with `#` is not a heading, and HTML is never interpreted. Every
//! line break the author typed is kept.
//!
//! [`to_markdown`] writes a parsed body as CommonMark in which everything
//! else shows exactly as typed, for clients that draw text with a Markdown
//! renderer. Such a renderer should still be told not to interpret HTML.
//! [`markdown_folded`] does so with the quotes inside quotes folded.
//! [`mentions`] says where the mentions are, for clients that show the
//! text as typed but a mention by name, [`post_links`] where the links to
//! posts are, and [`older_quotes`] where the quotes to fold are. [`excerpt`] is the start of what the author wrote,
//! on one line.

use std::ops::Range;

use nostr_sdk::prelude::{EventId, FromBech32, Kind, Nip19, Nip19Event, PublicKey, ToBech32};

/// A paragraph, a quote, a list or a code block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Lines of text. The line breaks are the author's.
    Paragraph(Vec<Line>),
    /// Lines that started with `>`, parsed again without it.
    Quote(Vec<Block>),
    /// Items that started with `-` or `*`, or with a number, each parsed
    /// again without it.
    List {
        /// The first item's number, if they have numbers. The others count
        /// up from it.
        start: Option<u32>,
        items: Vec<Vec<Block>>,
    },
    /// A fenced code block, shown exactly as written.
    Code { lang: Option<String>, text: String },
}

/// One line of a paragraph.
pub type Line = Vec<Span>;

/// A run of text within a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    Text {
        text: String,
        style: Style,
    },
    /// `` `code` ``, without the backticks.
    Code(String),
    /// A bare `http://` or `https://` URL.
    Url(String),
    /// A `nostr:npub1…` or `nostr:nprofile1…` link: the person it names.
    Mention(PublicKey),
    /// A `nostr:nevent1…` or `nostr:note1…` link: the post it leads to.
    Post(EventId),
}

/// What a `nostr:` link in a body leads to, for a client to say in its own
/// words. The text around a link is its author's, and could say anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linked {
    Person(PublicKey),
    Post(EventId),
}

/// How a link to a post reads where there is no room to say which.
pub const A_POST: &str = "↗ a post";

/// How a run of text is emphasized.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    /// `**strong**`
    pub strong: bool,
    /// `*emphasis*`
    pub emphasis: bool,
}

/// Whether `c` could change how the text around it is shown instead of
/// being shown itself: control characters, which can move a terminal's
/// cursor and change its colors, and those that reorder text.
pub fn is_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

// --- Parsing -------------------------------------------------------------------

/// Find the conventions in a body.
pub fn parse(body: &str) -> Vec<Block> {
    let lines: Vec<&str> = body.lines().collect();
    blocks(&lines, &mut Finds::default(), Place::default())
}

/// The mentions in a body, in order: where each link is, as a byte range
/// of `body`, and whom it names. A link in code is not a mention; one in
/// a quote is.
pub fn mentions(body: &str) -> Vec<(Range<usize>, PublicKey)> {
    names(body)
        .into_iter()
        .filter_map(|n| match n.what {
            Named::Link(pubkey) => Some((n.range, pubkey)),
            _ => None,
        })
        .collect()
}

/// A place in a body where someone is named, outside code: a mention, or
/// what writing one starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// A byte range of the body.
    pub range: Range<usize>,
    /// In a `>` quote: someone else's words, left as they are.
    pub quoted: bool,
    pub what: Named,
}

/// How a [`Name`] names someone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// A mention: a `nostr:npub1…` or `nostr:nprofile1…` link.
    Link(PublicKey),
    /// A key as typed or pasted, `npub1…` or `@npub1…`.
    Key(PublicKey),
    /// `@word`, without the `@`: a name to look up.
    At(String),
}

/// A link to a post in a body, outside code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostRef {
    /// A byte range of the body.
    pub range: Range<usize>,
    pub id: EventId,
    /// Who wrote the post, as the link has it. Nothing checks that.
    pub author: Option<PublicKey>,
    /// In a `>` quote: someone else's words, left as they are.
    pub quoted: bool,
    /// Typed or pasted without its `nostr:`. It is text when reading; only
    /// writing makes it a link.
    pub bare: bool,
}

/// The links to posts in a body, in order, and the bare `nevent1…` and
/// `note1…` that writing makes links of.
pub fn post_refs(body: &str) -> Vec<PostRef> {
    let lines: Vec<&str> = body.lines().collect();
    let mut found = Finds::default();
    blocks(&lines, &mut found, Place::default());
    found
        .posts
        .into_iter()
        .map(|f| {
            let start = f.text.as_ptr() as usize - body.as_ptr() as usize;
            PostRef {
                range: start..start + f.text.len(),
                id: f.id,
                author: f.author,
                quoted: f.quoted,
                bare: f.bare,
            }
        })
        .collect()
}

/// The links to posts in a body, in order: where each is, as a byte range
/// of `body`, and the post it leads to. A link in code is not one; one in a
/// quote is.
pub fn post_links(body: &str) -> Vec<(Range<usize>, EventId)> {
    post_refs(body)
        .into_iter()
        .filter(|p| !p.bare)
        .map(|p| (p.range, p.id))
        .collect()
}

/// Everywhere a body names someone, in order: mentions, keys, and
/// `@word`s, outside code. An `@` inside a word, as in an email address,
/// starts nothing.
pub fn names(body: &str) -> Vec<Name> {
    let lines: Vec<&str> = body.lines().collect();
    let mut found = Finds::default();
    blocks(&lines, &mut found, Place::default());
    found
        .names
        .into_iter()
        .map(|f| {
            // Every line, and every piece of one, is a slice of `body`.
            let start = f.text.as_ptr() as usize - body.as_ptr() as usize;
            Name {
                range: start..start + f.text.len(),
                quoted: f.quoted,
                what: f.what,
            }
        })
        .collect()
}

/// The older quotes in a body: those [`markdown_folded`] folds, in the
/// same order. Each is a byte range of `body` that a client can replace
/// with something that stands for the quote. It starts at the end of the
/// line that says whose words they are, so that what stands for them goes
/// on that line, or else where the quote starts, and ends where the
/// quote's last line does.
pub fn older_quotes(body: &str) -> Vec<Range<usize>> {
    let lines: Vec<&str> = body.lines().collect();
    let mut found = Finds::default();
    blocks(&lines, &mut found, Place::default());
    let start = |s: &str| s.as_ptr() as usize - body.as_ptr() as usize;
    found
        .older
        .into_iter()
        .map(|q| {
            let from = match q.whose {
                Some(line) => start(line) + line.len(),
                None => start(q.first),
            };
            from..start(q.last) + q.last.len()
        })
        .collect()
}

/// What the parser meets on its way, besides the blocks.
#[derive(Default)]
struct Finds<'a> {
    names: Vec<Found<'a>>,
    posts: Vec<FoundPost<'a>>,
    older: Vec<Older<'a>>,
}

/// A [`PostRef`] as the parser meets it.
struct FoundPost<'a> {
    /// The link, a slice of the body.
    text: &'a str,
    id: EventId,
    author: Option<PublicKey>,
    quoted: bool,
    bare: bool,
}

/// An older quote as the parser meets it: slices of the body.
struct Older<'a> {
    /// The line that says whose words it holds, if there is one.
    whose: Option<&'a str>,
    first: &'a str,
    last: &'a str,
}

/// A [`Name`] as the parser meets it.
struct Found<'a> {
    /// The text that names, a slice of the body.
    text: &'a str,
    quoted: bool,
    what: Named,
}

/// A body as typed, with each mention replaced by `name` of the person it
/// names.
pub fn name_mentions(body: &str, name: impl Fn(&PublicKey) -> String) -> String {
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    for (range, pubkey) in mentions(body) {
        out.push_str(&body[at..range.start]);
        out.push_str(&name(&pubkey));
        at = range.end;
    }
    out.push_str(&body[at..]);
    out
}

/// What the lines being parsed are inside of.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    /// In so many `>` quotes, one inside the other.
    quotes: usize,
    /// In so many lists, one inside the other.
    lists: usize,
}

/// Quotes and lists go this deep, and what looks like a deeper one is text.
/// Anyone can write a line of a thousand `>` or dashes, and each level takes
/// stack: here, in the Markdown parser and where a client draws it.
const DEEPEST_QUOTE: usize = 20;
const DEEPEST_LIST: usize = 8;

/// Parse lines into blocks, adding to `found` where they name someone, and
/// the older quotes.
fn blocks<'a>(lines: &[&'a str], found: &mut Finds<'a>, place: Place) -> Vec<Block> {
    let item = |line: &'a str| list_item(line).filter(|_| place.lists < DEEPEST_LIST);
    let quoted = |line: &'a str| quoted(line).filter(|_| place.quotes < DEEPEST_QUOTE);
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
        } else if let Some((fence, lang)) = fence_open(line) {
            i += 1;
            let start = i;
            while i < lines.len() && !fence_close(lines[i], fence) {
                i += 1;
            }
            let text = lines[start..i].join("\n");
            i += 1; // the closing fence, if there is one
            out.push(Block::Code { lang, text });
        } else if quoted(line).is_some() {
            let mut inner = Vec::new();
            let start = i;
            while let Some(text) = lines.get(i).and_then(|l| quoted(l)) {
                inner.push(text);
                i += 1;
            }
            let older = found.older.len();
            let within = Place {
                quotes: place.quotes + 1,
                ..place
            };
            let quote = blocks(&inner, found, within);
            if place.quotes > 0 && is_long(&quote) {
                // It goes with everything in it.
                found.older.truncate(older);
                let above = lines[..start].iter().rfind(|l| !l.trim().is_empty());
                found.older.push(Older {
                    whose: above
                        .filter(|_| out.last().is_some_and(says_whose))
                        .map(|l| l.trim_end()),
                    first: line,
                    last: lines[i - 1],
                });
            }
            out.push(Block::Quote(quote));
        } else if item(line).is_some() {
            out.push(list(lines, &mut i, found, place));
        } else {
            let mut para = Vec::new();
            while let Some(&l) = lines.get(i) {
                // Right under text, only a list's first number starts one:
                // a sentence can wrap just before `1984.`.
                let starts_list = item(l).is_some_and(|i| i.number.is_none_or(|n| n == 1));
                if l.trim().is_empty()
                    || fence_open(l).is_some()
                    || quoted(l).is_some()
                    || starts_list
                {
                    break;
                }
                para.push(spans(l.trim_end(), found, place.quotes > 0));
                i += 1;
            }
            out.push(Block::Paragraph(para));
        }
    }
    out
}

/// The list whose first item is at `lines[*i]`, moving `i` past it.
///
/// What belongs to an item is indented at least two spaces more than its
/// marker, blank lines or not. That is less than CommonMark asks for under
/// a number, where two spaces are an easy mistake. A line that isn't
/// indented ends the list, where CommonMark would take it as the rest of
/// the item.
fn list<'a>(lines: &[&'a str], i: &mut usize, found: &mut Finds<'a>, place: Place) -> Block {
    let written = |from: usize| (from..lines.len()).find(|&n| !lines[n].trim().is_empty());
    let within = Place {
        lists: place.lists + 1,
        ..place
    };
    let mut items = Vec::new();
    let mut start = None;
    let mut last = None;
    while let Some(n) = written(*i)
        && let Some(item) = list_item(lines[n])
        && (items.is_empty() || continues(start, last, items.len(), item.number))
    {
        let mut inner = vec![item.text];
        *i = n + 1;
        while let Some(n) = written(*i)
            && indentation(lines[n]) >= item.indent + 2
        {
            inner.extend(lines[*i..=n].iter().map(|l| dedent(l, item.width)));
            *i = n + 1;
        }
        if items.is_empty() {
            start = item.number;
        }
        last = item.number;
        items.push(blocks(&inner, found, within));
    }
    Block::List { start, items }
}

/// Whether an item with this `number`, or none, goes on with a list of
/// `count` items, whose first and last have these. The numbers shown count
/// up from the first, so an item they would change starts a list of its
/// own. Only when all of them are the same, the Markdown habit of writing
/// `1.` each time, do they count up instead.
fn continues(first: Option<u32>, last: Option<u32>, count: usize, number: Option<u32>) -> bool {
    match (first, last, number) {
        (None, None, None) => true,
        (Some(first), Some(last), Some(number)) => {
            let same = first == last;
            (same && number == first) || ((!same || count == 1) && number == last + 1)
        }
        _ => false,
    }
}

/// The first line of a list item.
struct Item<'a> {
    /// The number it starts with, unless it is a bullet.
    number: Option<u32>,
    /// How far its marker is indented, and how far its text, in columns.
    indent: usize,
    width: usize,
    text: &'a str,
}

/// A line that starts a list item: `-`, `*`, `1.` or `1)`, a space, and
/// some text. A `+` is not a marker: in a list of pros and cons it says
/// something that a bullet wouldn't.
fn list_item(line: &str) -> Option<Item<'_>> {
    let rest = unindent(line)?;
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, marker) = match digits {
        0 if rest.starts_with(['-', '*']) => (None, 1),
        // `007.` would lose its zeros.
        1..=9 if digits == 1 || !rest.starts_with('0') => {
            rest[digits..].strip_prefix(['.', ')'])?;
            (Some(rest[..digits].parse().ok()?), digits + 1)
        }
        _ => return None,
    };
    let text = rest[marker..].trim_start_matches([' ', '\t']);
    let start = line.len() - text.len();
    if text.trim().is_empty() || rest.len() - text.len() == marker || is_rule(rest) {
        return None;
    }
    Some(Item {
        number,
        indent: line.len() - rest.len(),
        width: columns(&line[..start]),
        text,
    })
}

/// `- - -` or `* * *`, a line across the page in Markdown.
fn is_rule(line: &str) -> bool {
    ['-', '*'].iter().any(|mark| {
        line.chars().filter(|c| c == mark).count() >= 3
            && line.chars().all(|c| c == *mark || c.is_whitespace())
    })
}

/// How many columns some text takes, with tabs stopping at every fourth.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |at, c| match c {
        '\t' => at + 4 - at % 4,
        _ => at + 1,
    })
}

/// How far a line is indented, in columns.
fn indentation(line: &str) -> usize {
    columns(&line[..line.len() - line.trim_start_matches([' ', '\t']).len()])
}

/// A line without the first `width` columns of its indentation, or without
/// all of it if there is less.
fn dedent(line: &str, width: usize) -> &str {
    let mut at = 0;
    for (i, c) in line.char_indices() {
        if at >= width || !matches!(c, ' ' | '\t') {
            return &line[i..];
        }
        at += if c == '\t' { 4 - at % 4 } else { 1 };
    }
    &line[line.len()..]
}

/// Up to three spaces of indentation, as CommonMark allows before a quote
/// marker, a list item or a fence.
fn unindent(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len() - rest.len() <= 3).then_some(rest)
}

/// A line opening a code block: three or more backticks, then perhaps a
/// language name. Returns the number of backticks and the language.
fn fence_open(line: &str) -> Option<(usize, Option<String>)> {
    let rest = unindent(line)?;
    let n = run_len(rest, '`');
    if n < 3 {
        return None;
    }
    let info = &rest[n..];
    if info.contains('`') {
        return None; // `` ```code``` `` on one line is inline code
    }
    let lang = info
        .split_whitespace()
        .next()
        .filter(|w| {
            w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-_.#".contains(c))
        })
        .map(str::to_string);
    Some((n, lang))
}

/// A line closing a code block opened with `n` backticks.
fn fence_close(line: &str, n: usize) -> bool {
    let rest = line.trim();
    rest.len() >= n && rest.chars().all(|c| c == '`')
}

/// The text of a quoted line, without its `>` and the space after it.
fn quoted(line: &str) -> Option<&str> {
    let rest = unindent(line)?.strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// How many times `c` repeats at the start of `s`.
fn run_len(s: &str, c: char) -> usize {
    s.len() - s.trim_start_matches(c).len()
}

/// A piece of a line before emphasis markers are paired up.
enum Token {
    Text(String),
    /// One (`*`) or two (`**`) asterisks that may open or close emphasis.
    Marker {
        size: usize,
        open: bool,
        close: bool,
    },
    Code(String),
    Url(String),
    Mention(PublicKey),
    Post(EventId),
}

fn spans<'a>(line: &'a str, found: &mut Finds<'a>, quoted: bool) -> Line {
    resolve(tokens(line, found, quoted))
}

fn tokens<'a>(line: &'a str, found: &mut Finds<'a>, quoted: bool) -> Vec<Token> {
    let Finds { names, posts, .. } = found;
    let mut found_here = |text: &'a str, what: Named| {
        names.push(Found { text, quoted, what });
    };
    let mut out = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while let Some(c) = line[i..].chars().next() {
        let rest = &line[i..];
        let prev = line[..i].chars().next_back();
        // Links and names start here if anywhere. Each of them is looked for
        // as far as it could go, so looking inside a word, at every letter of
        // a long one, would take forever.
        let at_word = !prev.is_some_and(char::is_alphanumeric);
        if c == '`' {
            let n = run_len(rest, '`');
            if let Some(len) = code_len(&rest[n..], n) {
                push_text(&mut out, &mut text);
                out.push(Token::Code(strip_padding(&rest[n..n + len]).to_string()));
                i += n + len + n;
            } else {
                text.push_str(&rest[..n]);
                i += n;
            }
        } else if c == '*' {
            let n = run_len(rest, '*');
            let next = rest[n..].chars().next();
            // CommonMark's flanking rules, simplified: a marker opens before
            // text and not inside a word, and closes the same way after it.
            let open = next.is_some_and(|c| !c.is_whitespace())
                && !prev.is_some_and(char::is_alphanumeric);
            let close = prev.is_some_and(|c| !c.is_whitespace())
                && !next.is_some_and(char::is_alphanumeric);
            if n <= 3 && (open || close) {
                push_text(&mut out, &mut text);
                let sizes: &[usize] = match (n, close) {
                    (1, _) => &[1],
                    (2, _) => &[2],
                    (_, true) => &[1, 2],
                    (_, false) => &[2, 1],
                };
                for &size in sizes {
                    out.push(Token::Marker { size, open, close });
                }
            } else {
                text.push_str(&rest[..n]);
            }
            i += n;
        } else if let Some(len) = at_word.then(|| url_len(rest)).flatten() {
            push_text(&mut out, &mut text);
            out.push(Token::Url(rest[..len].to_string()));
            i += len;
        } else if let Some((len, pubkey)) = at_word.then(|| mention_len(rest)).flatten() {
            push_text(&mut out, &mut text);
            found_here(&rest[..len], Named::Link(pubkey));
            out.push(Token::Mention(pubkey));
            i += len;
        } else if let Some(post) = at_word
            .then(|| post_len(rest))
            .flatten()
            // Not the end of an address, as in `njump.me/nevent1…`.
            .filter(|post| {
                !post.bare || prev.is_none_or(|c| c.is_whitespace() || "([<\"'*".contains(c))
            })
        {
            let link = &rest[..post.len];
            posts.push(FoundPost {
                text: link,
                id: post.id,
                author: post.author,
                quoted,
                bare: post.bare,
            });
            if post.bare {
                text.push_str(link);
            } else {
                push_text(&mut out, &mut text);
                out.push(Token::Post(post.id));
            }
            i += post.len;
        } else if let Some((len, what)) = at_word.then(|| name_len(rest)).flatten() {
            // Text when reading; only writing makes it a mention.
            found_here(&rest[..len], what);
            text.push_str(&rest[..len]);
            i += len;
        } else {
            text.push(c);
            i += c.len_utf8();
        }
    }
    push_text(&mut out, &mut text);
    out
}

fn push_text(out: &mut Vec<Token>, text: &mut String) {
    if !text.is_empty() {
        out.push(Token::Text(std::mem::take(text)));
    }
}

/// Where a code span opened with `n` backticks ends: the start of the next
/// run of exactly `n` backticks in `s`, if the span is not empty.
fn code_len(s: &str, n: usize) -> Option<usize> {
    let mut i = 0;
    while let Some(pos) = s[i..].find('`') {
        let start = i + pos;
        let m = run_len(&s[start..], '`');
        if m == n {
            return (start > 0).then_some(start);
        }
        i = start + m;
    }
    None
}

/// `` ` a ` `` holds `a`: one space on each side is padding, as in
/// CommonMark, unless the code is only spaces.
fn strip_padding(code: &str) -> &str {
    if code.len() >= 2 && code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
        &code[1..code.len() - 1]
    } else {
        code
    }
}

/// The length of a bare URL at the start of `s`, without punctuation that
/// probably ends the sentence around it.
fn url_len(s: &str) -> Option<usize> {
    let lower = s.get(..8)?.to_ascii_lowercase();
    let scheme = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return None;
    };
    let mut end = s
        .find(|c: char| c.is_whitespace() || c.is_control() || "<>\"`".contains(c))
        .unwrap_or(s.len());
    // How many more brackets it closes than it opens.
    let count = |c: char| s[..end].matches(c).count();
    let mut round = count(')').saturating_sub(count('('));
    let mut square = count(']').saturating_sub(count('['));
    while let Some(last) = s[..end].chars().next_back() {
        match last {
            ')' if round > 0 => round -= 1,
            ']' if square > 0 => square -= 1,
            c if ".,:;!?'*".contains(c) => {}
            _ => break,
        }
        end -= last.len_utf8();
    }
    (end > scheme).then_some(end)
}

/// What starts a link to something on Nostr (NIP-21).
const SCHEME: &str = "nostr:";

/// `s` without the `nostr:` it starts with, if it does.
fn without_scheme(s: &str) -> Option<&str> {
    s.get(..SCHEME.len())?
        .eq_ignore_ascii_case(SCHEME)
        .then(|| &s[SCHEME.len()..])
}

/// A link to a post at the start of a text.
struct PostLen {
    len: usize,
    id: EventId,
    author: Option<PublicKey>,
    bare: bool,
}

/// The link to a post at the start of `s`: a `nevent1…` or a `note1…`,
/// with `nostr:` before it or without (`bare`).
fn post_len(s: &str) -> Option<PostLen> {
    let rest = without_scheme(s);
    let (bare, rest) = (rest.is_none(), rest.unwrap_or(s));
    // Told apart at once, as this is asked of every letter.
    let starts = |prefix: &str| {
        rest.get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
    };
    if !starts("nevent1") && !starts("note1") {
        return None;
    }
    let len = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    let (id, author) = match Nip19::from_bech32(&rest[..len].to_ascii_lowercase()).ok()? {
        Nip19::EventId(id) => (id, None),
        Nip19::Event(event) => (event.event_id, event.author),
        _ => return None,
    };
    Some(PostLen {
        len: s.len() - rest.len() + len,
        id,
        author,
        bare,
    })
}

/// The length of a mention at the start of `s`, a `nostr:` link to an
/// `npub1…` or an `nprofile1…`, and whom it names. Other `nostr:` links,
/// to posts for one, are not mentions.
fn mention_len(s: &str) -> Option<(usize, PublicKey)> {
    if !s.get(..SCHEME.len())?.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let rest = &s[SCHEME.len()..];
    let len = rest
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(rest.len());
    // Bech32 is all lowercase or all uppercase.
    let pubkey = match Nip19::from_bech32(&rest[..len].to_ascii_lowercase()).ok()? {
        Nip19::Pubkey(pubkey) => pubkey,
        Nip19::Profile(profile) => profile.public_key,
        _ => return None,
    };
    Some((SCHEME.len() + len, pubkey))
}

/// The length of a key or an `@word` at the start of `s`, and what it is:
/// `npub1…` or `@npub1…` as a key, or else `@` and a name made of letters,
/// digits, `_`, `-` and `.`, without the punctuation that ends a sentence.
fn name_len(s: &str) -> Option<(usize, Named)> {
    if let Some(rest) = s.strip_prefix('@') {
        if let Some((len, pubkey)) = key_len(rest) {
            return Some((1 + len, Named::Key(pubkey)));
        }
        let len = rest
            .find(|c: char| !(c.is_alphanumeric() || "_-.".contains(c)))
            .unwrap_or(rest.len());
        let word = rest[..len].trim_end_matches(['.', '-']);
        return (!word.is_empty()).then(|| (1 + word.len(), Named::At(word.to_string())));
    }
    key_len(s).map(|(len, pubkey)| (len, Named::Key(pubkey)))
}

/// The length of an `npub1…` key at the start of `s`, and the key.
fn key_len(s: &str) -> Option<(usize, PublicKey)> {
    if !s.get(..5)?.eq_ignore_ascii_case("npub1") {
        return None;
    }
    let len = s
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(s.len());
    let pubkey = PublicKey::from_bech32(&s[..len].to_ascii_lowercase()).ok()?;
    Some((len, pubkey))
}

/// Pair up emphasis markers and turn tokens into spans. A marker that
/// pairs with nothing is plain text.
fn resolve(tokens: Vec<Token>) -> Line {
    let mut paired = vec![false; tokens.len()];
    let mut open: Vec<usize> = Vec::new();
    // How many of those are `*`, and how many `**`: looking through all of
    // them for one that isn't there adds up.
    let mut waiting = [0, 0];
    for (i, token) in tokens.iter().enumerate() {
        let Token::Marker {
            size,
            open: can_open,
            close: can_close,
        } = token
        else {
            continue;
        };
        if *can_close && waiting[size - 1] > 0 {
            let opener = open
                .iter()
                .rposition(|&j| matches!(tokens[j], Token::Marker { size: s, .. } if s == *size));
            if let Some(pos) = opener {
                paired[open[pos]] = true;
                paired[i] = true;
                // Markers opened inside the pair and never closed stay text.
                for j in open.drain(pos..) {
                    if let Token::Marker { size, .. } = tokens[j] {
                        waiting[size - 1] -= 1;
                    }
                }
                continue;
            }
        }
        if *can_open {
            waiting[size - 1] += 1;
            open.push(i);
        }
    }

    let mut out: Line = Vec::new();
    let mut style = Style::default();
    for (token, paired) in tokens.into_iter().zip(paired) {
        match token {
            Token::Text(t) => push_span(&mut out, &t, style),
            Token::Marker { size, .. } if paired => match size {
                1 => style.emphasis = !style.emphasis,
                _ => style.strong = !style.strong,
            },
            Token::Marker { size, .. } => push_span(&mut out, &"*".repeat(size), style),
            Token::Code(c) => out.push(Span::Code(c)),
            Token::Url(u) => out.push(Span::Url(u)),
            Token::Mention(pubkey) => out.push(Span::Mention(pubkey)),
            Token::Post(id) => out.push(Span::Post(id)),
        }
    }
    out
}

/// Append text, joining it to the last span if that has the same style.
fn push_span(out: &mut Line, text: &str, style: Style) {
    if let Some(Span::Text {
        text: last,
        style: s,
    }) = out.last_mut()
        && *s == style
    {
        last.push_str(text);
        return;
    }
    out.push(Span::Text {
        text: text.to_string(),
        style,
    });
}

// --- Writing CommonMark --------------------------------------------------------

const NBSP: char = '\u{a0}';

/// A body as CommonMark that shows everything apart from the conventions
/// exactly as typed: other punctuation is escaped, line breaks are hard
/// breaks, and spaces that a Markdown renderer would fold are kept. Each
/// mention is a link to `nostr:npub1…`, its text `name` of the person, and
/// each link to a post one to `nostr:note1…`, its text `name` of the post.
pub fn markdown(body: &str, name: impl Fn(Linked) -> String) -> String {
    to_markdown(&parse(body), &name)
}

/// One line of plain text as CommonMark that shows exactly as written,
/// with nothing in it interpreted, not even the conventions: for keys,
/// paths and names shown in a text view the mouse can select.
pub fn literal(line: &str) -> String {
    let mut out = String::new();
    push_escaped(&mut out, line);
    out
}

/// Parsed blocks as CommonMark. See [`markdown`].
pub fn to_markdown(blocks: &[Block], name: &dyn Fn(Linked) -> String) -> String {
    blocks
        .iter()
        .zip(delimiters(blocks))
        .map(|(block, delimiter)| block_markdown(block, delimiter, name))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A quote inside a quote is folded when it takes more lines than this.
/// The line that stands for it would save nothing for a shorter one.
const FOLD_OVER: usize = 3;
/// Characters taken to fit on a line, to tell how long a quote is.
const LINE: usize = 80;

/// [`markdown`], with the older quotes folded: a quote inside a quote,
/// unless it is only a few lines, is a link that says so, on the line
/// before it that says whose words they are. [`folded`] gives the number
/// of the quote from the link's URL, for the client to ask for the body
/// again with that one `open`: all of it, and a link that hides it.
pub fn markdown_folded(
    body: &str,
    name: impl Fn(Linked) -> String,
    open: impl Fn(usize) -> bool,
) -> String {
    fold(&parse(body), &name, &open, false, &mut 0)
}

fn fold(
    blocks: &[Block],
    name: &dyn Fn(Linked) -> String,
    open: &dyn Fn(usize) -> bool,
    quoted: bool,
    next: &mut usize,
) -> String {
    let mut out: Vec<String> = Vec::new();
    for (i, (block, delimiter)) in blocks.iter().zip(delimiters(blocks)).enumerate() {
        match block {
            Block::Quote(inner) if quoted && is_long(inner) => {
                let n = *next;
                *next += 1;
                let what = if open(n) { "Hide" } else { "Show" };
                let link = format!("[{what} older quotes]({FOLD_URL}{n})");
                match out.last_mut() {
                    Some(line) if says_whose(&blocks[i - 1]) => {
                        line.push(' ');
                        line.push_str(&link);
                    }
                    _ => out.push(link),
                }
                if open(n) {
                    out.push(block_markdown(block, delimiter, name));
                }
            }
            Block::Quote(inner) => {
                out.push(quote_markdown(&fold(inner, name, open, true, next)));
            }
            Block::List { start, items } => {
                let items = items.iter().map(|b| fold(b, name, open, quoted, next));
                out.push(list_markdown(*start, items, delimiter));
            }
            _ => out.push(block_markdown(block, delimiter, name)),
        }
    }
    out.join("\n\n")
}

/// Whether a quote inside a quote is long enough to fold.
fn is_long(quote: &[Block]) -> bool {
    line_count(quote) > FOLD_OVER
}

/// About how many lines some blocks take.
fn line_count(blocks: &[Block]) -> usize {
    let wrapped = |line: &Line| {
        let chars: usize = line
            .iter()
            .map(|span| match span {
                Span::Text { text, .. } | Span::Code(text) | Span::Url(text) => {
                    text.chars().count()
                }
                Span::Mention(_) => 12,
                Span::Post(_) => 40,
            })
            .sum();
        chars.div_ceil(LINE).max(1)
    };
    blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(lines) => lines.iter().map(wrapped).sum(),
            Block::Quote(inner) => line_count(inner),
            Block::List { items, .. } => items.iter().map(|item| line_count(item)).sum(),
            Block::Code { text, .. } => text.lines().count(),
        })
        .sum()
}

/// Whether a block ends with the line that introduces a quote.
fn says_whose(block: &Block) -> bool {
    let Block::Paragraph(lines) = block else {
        return false;
    };
    matches!(
        lines.last().and_then(|line| line.last()),
        Some(Span::Text { text, .. }) if is_attribution(text)
    )
}

/// Whether a line says whose words the quote under it holds, as `NAME
/// wrote:` does.
pub fn is_attribution(line: &str) -> bool {
    let line = line.trim_end();
    line.ends_with("wrote:") || line.ends_with("writes:")
}

/// The URL of a folded quote's link, before its number. Nobody can write
/// one in a post: only `http` and `https` URLs, mentions and links to posts
/// are links.
const FOLD_URL: &str = "kremvax-quote:";

/// The quote a link of [`markdown_folded`] shows or hides.
pub fn folded(url: &str) -> Option<usize> {
    url.strip_prefix(FOLD_URL)?.parse().ok()
}

fn quote_markdown(inner: &str) -> String {
    inner
        .lines()
        .map(|l| {
            if l.is_empty() {
                ">".to_string()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Items, already Markdown, as a list.
fn list_markdown(
    start: Option<u32>,
    items: impl Iterator<Item = String>,
    delimiter: char,
) -> String {
    items
        .enumerate()
        .map(|(i, item)| {
            let marker = match start {
                Some(n) => format!("{}{delimiter} ", n as usize + i),
                None => "- ".to_string(),
            };
            let indent = " ".repeat(marker.len());
            let lines = item.lines().enumerate().map(|(n, line)| match n {
                0 => format!("{marker}{line}"),
                _ if line.is_empty() => String::new(),
                _ => format!("{indent}{line}"),
            });
            lines.collect::<Vec<_>>().join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What goes after the numbers of each block that is a list. A Markdown
/// parser takes two lists in a row as one unless this differs.
fn delimiters(blocks: &[Block]) -> impl Iterator<Item = char> {
    blocks.iter().scan(')', |last, block| {
        *last = match block {
            Block::List { .. } if *last == ')' => '.',
            _ => ')',
        };
        Some(*last)
    })
}

/// A block as CommonMark. The numbers of a list have `delimiter` after them.
fn block_markdown(block: &Block, delimiter: char, name: &dyn Fn(Linked) -> String) -> String {
    match block {
        Block::Paragraph(lines) => lines
            .iter()
            .map(|l| line_markdown(l, name))
            .collect::<Vec<_>>()
            .join("\\\n"),
        Block::Quote(inner) => quote_markdown(&to_markdown(inner, name)),
        Block::List { start, items } => {
            let items = items.iter().map(|item| to_markdown(item, name));
            list_markdown(*start, items, delimiter)
        }
        Block::Code { lang, text } => {
            let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
            let lang = lang.as_deref().unwrap_or("");
            if text.is_empty() {
                format!("{fence}{lang}\n{fence}")
            } else {
                format!("{fence}{lang}\n{text}\n{fence}")
            }
        }
    }
}

fn line_markdown(line: &[Span], name: &dyn Fn(Linked) -> String) -> String {
    let mut out = String::new();
    for span in line {
        match span {
            Span::Text { text, style } => {
                let core = text.trim_matches(char::is_whitespace);
                let start = text.len() - text.trim_start_matches(char::is_whitespace).len();
                let (lead, trail) = (&text[..start], &text[start + core.len()..]);
                push_spaces(&mut out, lead);
                if !core.is_empty() {
                    let marker = match (style.strong, style.emphasis) {
                        (true, true) => "***",
                        (true, false) => "**",
                        (false, true) => "*",
                        (false, false) => "",
                    };
                    out.push_str(marker);
                    push_escaped(&mut out, core);
                    out.push_str(marker);
                }
                push_spaces(&mut out, trail);
            }
            Span::Code(code) => {
                let ticks = "`".repeat(longest_run(code, '`') + 1);
                let pad = code.starts_with('`')
                    || code.ends_with('`')
                    || (code.starts_with(' ') && code.ends_with(' '));
                let pad = if pad { " " } else { "" };
                out.push_str(&format!("{ticks}{pad}{code}{pad}{ticks}"));
            }
            Span::Url(url) => out.push_str(&format!("<{url}>")),
            Span::Mention(pubkey) => {
                push_link(
                    &mut out,
                    &name(Linked::Person(*pubkey)),
                    &mention_url(pubkey),
                );
            }
            Span::Post(id) => {
                let url = format!("{SCHEME}{}", id.to_bech32().expect("an id encodes"));
                push_link(&mut out, &name(Linked::Post(*id)), &url);
            }
        }
    }
    out
}

/// A Markdown link to `url` that says `label`, on one line: the name of a
/// person or of a thread can hold anything.
fn push_link(out: &mut String, label: &str, url: &str) {
    let label: String = label
        .chars()
        .map(|c| {
            if c.is_whitespace() || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    out.push('[');
    push_escaped(out, &label);
    out.push_str("](");
    out.push_str(url);
    out.push(')');
}

/// The link to a post, for another post's text: `nostr:nevent1…`. It says
/// who wrote it, which helps other clients find it.
pub fn post_url(id: &EventId, author: &PublicKey) -> String {
    let event = Nip19Event::new(*id).author(*author).kind(Kind::Comment);
    format!("{SCHEME}{}", event.to_bech32().expect("an event encodes"))
}

/// The post a link leads to, from the URL of a link in [`markdown`] or from
/// [`post_url`]'s.
pub fn linked_post(url: &str) -> Option<EventId> {
    let post = post_len(url)?;
    (!post.bare && post.len == url.len()).then_some(post.id)
}

/// The URL a mention links to: `nostr:npub1…`.
pub fn mention_url(pubkey: &PublicKey) -> String {
    format!("nostr:{}", pubkey.to_bech32().expect("a key encodes"))
}

/// The person a mention's link names, from [`mention_url`]'s URL.
pub fn mentioned(url: &str) -> Option<PublicKey> {
    match mention_len(url)? {
        (len, pubkey) if len == url.len() => Some(pubkey),
        _ => None,
    }
}

/// Text with every ASCII punctuation character escaped, so that nothing
/// in it is Markdown syntax.
fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        if c.is_whitespace() {
            push_spaces(out, c.encode_utf8(&mut [0; 4]));
        } else {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
    }
}

/// Whitespace that a renderer would fold or treat as indentation becomes
/// no-break spaces: at the start of a line, after another space, and tabs.
fn push_spaces(out: &mut String, spaces: &str) {
    for c in spaces.chars() {
        let after_space = out.is_empty() || out.ends_with([' ', NBSP, '\n']);
        match c {
            '\t' => out.extend([NBSP; 4]),
            ' ' if after_space => out.push(NBSP),
            c => out.push(c),
        }
    }
}

/// The longest run of `c` anywhere in `s`.
fn longest_run(s: &str, c: char) -> usize {
    s.split(|x| x != c).map(str::len).max().unwrap_or(0)
}

// --- Excerpts ------------------------------------------------------------------

/// The start of what a post's author wrote themselves, on one line of at
/// most `max` characters, with `…` after it when there is more: without
/// what they quote, nor the `NAME wrote:` before it, and without the marks
/// of emphasis and code. A mention shows as `name` of the person, and a link
/// to a post as `name` of the post. A post that only quotes gives the start
/// of its quote, after a `>`.
pub fn excerpt(body: &str, max: usize, name: impl Fn(Linked) -> String) -> String {
    let blocks = parse(body);
    let mut out = String::new();
    own_words(&blocks, max, &name, &mut out);
    if out.is_empty() {
        for block in &blocks {
            if let Block::Quote(quoted) = block {
                own_words(quoted, max, &name, &mut out);
            }
            if !out.is_empty() {
                out.insert_str(0, "> ");
                break;
            }
        }
    }
    crate::view::one_line(&out, max)
}

/// Add the words of `blocks` outside quotes to `out`, until it has more
/// than `max` characters.
fn own_words(blocks: &[Block], max: usize, name: &impl Fn(Linked) -> String, out: &mut String) {
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::Paragraph(lines) => {
                let quotes_next = matches!(blocks.get(i + 1), Some(Block::Quote(_)));
                for (n, line) in lines.iter().enumerate() {
                    let line: String = line
                        .iter()
                        .map(|span| match span {
                            Span::Text { text, .. } | Span::Code(text) | Span::Url(text) => {
                                text.clone()
                            }
                            Span::Mention(pubkey) => name(Linked::Person(*pubkey)),
                            Span::Post(id) => name(Linked::Post(*id)),
                        })
                        .collect();
                    if quotes_next && n + 1 == lines.len() && is_attribution(&line) {
                        continue;
                    }
                    add_words(out, &line);
                }
            }
            Block::List { start, items } => {
                for (n, item) in items.iter().enumerate() {
                    match start {
                        Some(start) => add_words(out, &format!("{}.", *start as usize + n)),
                        None => add_words(out, "•"),
                    }
                    own_words(item, max, name, out);
                }
            }
            Block::Code { text, .. } => add_words(out, text),
            Block::Quote(_) => {}
        }
        if out.chars().count() > max {
            return;
        }
    }
}

fn add_words(out: &mut String, text: &str) {
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
}

#[cfg(test)]
mod tests {
    use nostr_sdk::prelude::{Coordinate, Keys, Nip19Profile, RelayUrl};

    use super::*;

    fn spans(line: &str) -> Line {
        super::spans(line, &mut Finds::default(), false)
    }

    /// Mentions named by their npub's first characters, as `@npub1abcd`.
    fn markdown(body: &str) -> String {
        super::markdown(body, called)
    }

    /// Posts are called by their id's first characters, as `^ab12`.
    fn called(linked: Linked) -> String {
        match linked {
            Linked::Person(pubkey) => short(&pubkey),
            Linked::Post(id) => format!("^{}", &id.to_hex()[..4]),
        }
    }

    fn short(pubkey: &PublicKey) -> String {
        format!("@{}", &pubkey.to_bech32().unwrap()[..9])
    }

    fn key() -> PublicKey {
        Keys::generate().public_key()
    }

    fn npub(pubkey: &PublicKey) -> String {
        pubkey.to_bech32().unwrap()
    }

    fn nprofile(pubkey: &PublicKey) -> String {
        let relay = RelayUrl::parse("wss://relay.example.com").unwrap();
        Nip19Profile::new(*pubkey, [relay]).to_bech32().unwrap()
    }

    fn text(t: &str) -> Span {
        Span::Text {
            text: t.to_string(),
            style: Style::default(),
        }
    }

    fn styled(t: &str, strong: bool, emphasis: bool) -> Span {
        Span::Text {
            text: t.to_string(),
            style: Style { strong, emphasis },
        }
    }

    fn para(lines: &[&[Span]]) -> Block {
        Block::Paragraph(lines.iter().map(|l| l.to_vec()).collect())
    }

    #[test]
    fn paragraphs_keep_their_line_breaks() {
        assert_eq!(
            parse("one\ntwo\n\n\nthree\r\n"),
            vec![
                para(&[&[text("one")], &[text("two")]]),
                para(&[&[text("three")]])
            ]
        );
        assert_eq!(parse(""), vec![]);
        assert_eq!(parse("  \n\t\n"), vec![]);
    }

    #[test]
    fn html_headings_and_tables_are_plain_text() {
        let body = "<b>hi</b> <script>alert(1)</script>\n# not a heading\n+ not a list\n-nor this\n---\n| a | b |\n[link](http://x.org)";
        let blocks = parse(body);
        let Block::Paragraph(lines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(blocks.len(), 1);
        assert_eq!(lines[0], vec![text("<b>hi</b> <script>alert(1)</script>")]);
        assert_eq!(lines[1], vec![text("# not a heading")]);
        assert_eq!(lines[6][0], text("[link]("));
    }

    #[test]
    fn emphasis_strong_and_both() {
        assert_eq!(
            spans("an *em* and **strong** and ***both***."),
            vec![
                text("an "),
                styled("em", false, true),
                text(" and "),
                styled("strong", true, false),
                text(" and "),
                styled("both", true, true),
                text("."),
            ]
        );
        assert_eq!(
            spans("**a *b* c**"),
            vec![
                styled("a ", true, false),
                styled("b", true, true),
                styled(" c", true, false)
            ]
        );
    }

    #[test]
    fn asterisks_that_are_not_emphasis_stay() {
        for s in [
            "2 * 3 * 4",
            "a*b*c",
            "*nothing closes",
            "**",
            "trailing *",
            "* list-like",
            "****four****",
        ] {
            assert_eq!(spans(s), vec![text(s)], "{s}");
        }
        assert_eq!(
            spans("**a *b** c*"),
            vec![styled("a *b", true, false), text(" c*")]
        );
    }

    #[test]
    fn code_spans_are_raw() {
        assert_eq!(
            spans("use `a*b*c` or ``x ` y`` here"),
            vec![
                text("use "),
                Span::Code("a*b*c".into()),
                text(" or "),
                Span::Code("x ` y".into()),
                text(" here"),
            ]
        );
        assert_eq!(spans("` <b> `"), vec![Span::Code("<b>".into())]);
        assert_eq!(spans("an ` unclosed"), vec![text("an ` unclosed")]);
        assert_eq!(spans("empty `` code"), vec![text("empty `` code")]);
    }

    #[test]
    fn bare_urls() {
        assert_eq!(
            spans("See https://example.com/a_(b)?q=1, or (http://x.org/)."),
            vec![
                text("See "),
                Span::Url("https://example.com/a_(b)?q=1".into()),
                text(", or ("),
                Span::Url("http://x.org/".into()),
                text(")."),
            ]
        );
        assert_eq!(
            spans("*see https://x.org*"),
            vec![
                styled("see ", false, true),
                Span::Url("https://x.org".into())
            ]
        );
        assert_eq!(spans("https://"), vec![text("https://")]);
        assert_eq!(spans("xhttps://x.org"), vec![text("xhttps://x.org")]);
        assert_eq!(
            spans("<https://x.org>"),
            vec![text("<"), Span::Url("https://x.org".into()), text(">")]
        );
    }

    #[test]
    fn quotes_nest_and_hold_code() {
        let body = "bob wrote:\n> first\n>\n>> older\n> ```\n> *raw*\n> ```\nmine";
        assert_eq!(
            parse(body),
            vec![
                para(&[&[text("bob wrote:")]]),
                Block::Quote(vec![
                    para(&[&[text("first")]]),
                    Block::Quote(vec![para(&[&[text("older")]])]),
                    Block::Code {
                        lang: None,
                        text: "*raw*".into()
                    },
                ]),
                para(&[&[text("mine")]]),
            ]
        );
    }

    #[test]
    fn fenced_code() {
        assert_eq!(
            parse("```rust\nfn main() {\n\n    <b>\n}\n```\nafter"),
            vec![
                Block::Code {
                    lang: Some("rust".into()),
                    text: "fn main() {\n\n    <b>\n}".into()
                },
                para(&[&[text("after")]]),
            ]
        );
        // Unclosed: runs to the end. A longer fence needs a longer close.
        assert_eq!(
            parse("````\n```\nstill code"),
            vec![Block::Code {
                lang: None,
                text: "```\nstill code".into()
            }]
        );
        // Backticks on one line are inline code, not a fence.
        assert_eq!(parse("```x```"), vec![para(&[&[Span::Code("x".into())]])]);
        // A language name with odd characters is ignored.
        assert_eq!(
            parse("```<script>\nx\n```"),
            vec![Block::Code {
                lang: None,
                text: "x".into()
            }]
        );
    }

    /// A list of one-line items.
    fn list(start: Option<u32>, items: &[&str]) -> Block {
        Block::List {
            start,
            items: items.iter().map(|i| vec![para(&[&[text(i)]])]).collect(),
        }
    }

    #[test]
    fn lists_have_bullets_or_numbers() {
        assert_eq!(
            parse("- one\n* two\n\n-\tthree\n\nafter"),
            vec![
                list(None, &["one", "two", "three"]),
                para(&[&[text("after")]])
            ]
        );
        assert_eq!(
            parse("1. one\n2) two\n\n3. three"),
            vec![list(Some(1), &["one", "two", "three"])]
        );
        // The conventions work in an item.
        assert_eq!(
            parse("- *a* `b`"),
            vec![Block::List {
                start: None,
                items: vec![vec![para(&[&[
                    styled("a", false, true),
                    text(" "),
                    Span::Code("b".into())
                ]])]],
            }]
        );
        // A bullet, then a number: two lists.
        assert_eq!(
            parse("- a\n1. b"),
            vec![list(None, &["a"]), list(Some(1), &["b"])]
        );
    }

    #[test]
    fn a_list_can_follow_text_without_an_empty_line() {
        let text_then = |rest: Block| vec![para(&[&[text("Ask:")]]), rest];
        assert_eq!(parse("Ask:\n- a\n- b"), text_then(list(None, &["a", "b"])));
        assert_eq!(parse("Ask:\n1. a"), text_then(list(Some(1), &["a"])));
        // But a number other than 1 there is how the line wrapped.
        assert_eq!(
            parse("It began in\n1984. Then"),
            vec![para(&[&[text("It began in")], &[text("1984. Then")]])]
        );
        // Text that isn't indented ends the list, with no empty line either.
        assert_eq!(
            parse("- a\n- b\nSo there."),
            vec![list(None, &["a", "b"]), para(&[&[text("So there.")]])]
        );
    }

    #[test]
    fn items_hold_what_is_indented_under_them() {
        assert_eq!(
            parse("- one\n  more\n\n  still one\n  > said\n  ```\n  x\n\n    y\n  ```\n- two"),
            vec![Block::List {
                start: None,
                items: vec![
                    vec![
                        para(&[&[text("one")], &[text("more")]]),
                        para(&[&[text("still one")]]),
                        Block::Quote(vec![para(&[&[text("said")]])]),
                        Block::Code {
                            lang: None,
                            text: "x\n\n  y".into()
                        },
                    ],
                    vec![para(&[&[text("two")]])],
                ],
            }]
        );
    }

    #[test]
    fn lists_nest() {
        let nested = |start, inner| {
            vec![Block::List {
                start,
                items: vec![
                    vec![para(&[&[text("a")]]), inner],
                    vec![para(&[&[text("c")]])],
                ],
            }]
        };
        // Two spaces are enough, also under a number; so are three, four or
        // a tab.
        for indent in ["  ", "   ", "    ", "\t"] {
            for (first, last, start) in [("-", "-", None), ("1.", "2.", Some(1))] {
                let body = format!("{first} a\n{indent}- b\n{last} c");
                assert_eq!(parse(&body), nested(start, list(None, &["b"])), "{body:?}");
                let body = format!("{first} a\n\n{indent}1. b\n{last} c");
                assert_eq!(
                    parse(&body),
                    nested(start, list(Some(1), &["b"])),
                    "{body:?}"
                );
            }
        }
        // One space is not.
        assert_eq!(parse("- a\n - b"), vec![list(None, &["a", "b"])]);
    }

    /// Anyone can write a post that nests without end.
    #[test]
    fn lists_nest_only_so_deep() {
        fn depth(blocks: &[Block]) -> usize {
            let inner = |b: &Block| match b {
                Block::List { items, .. } => 1 + items.iter().map(|i| depth(i)).max().unwrap_or(0),
                Block::Quote(inner) => depth(inner),
                _ => 0,
            };
            blocks.iter().map(inner).max().unwrap_or(0)
        }
        let body = format!("{}x", "- ".repeat(20_000));
        assert_eq!(depth(&parse(&body)), DEEPEST_LIST);
        assert!(markdown(&body).ends_with('x'));
        let staircase: String = (0..500)
            .map(|n| format!("{}- {n}\n", "  ".repeat(n)))
            .collect();
        assert_eq!(depth(&parse(&staircase)), DEEPEST_LIST);
        assert!(markdown(&staircase).contains("499"));
    }

    /// Anyone can write a post of nothing but `>`. A program that follows
    /// each of them down runs out of stack, and stops.
    #[test]
    fn quotes_nest_only_so_deep() {
        fn depth(blocks: &[Block]) -> usize {
            let inner = |b: &Block| match b {
                Block::Quote(inner) => 1 + depth(inner),
                Block::List { items, .. } => items.iter().map(|i| depth(i)).max().unwrap_or(0),
                _ => 0,
            };
            blocks.iter().map(inner).max().unwrap_or(0)
        }
        // The deepest quote there is, and one deeper, which shows its `>`.
        let nested = |n: usize| format!("{}x", "> ".repeat(n));
        assert_eq!(depth(&parse(&nested(DEEPEST_QUOTE))), DEEPEST_QUOTE);
        assert!(!render(&nested(DEEPEST_QUOTE)).text.contains('>'));
        assert_eq!(depth(&parse(&nested(DEEPEST_QUOTE + 1))), DEEPEST_QUOTE);
        assert_eq!(render(&nested(DEEPEST_QUOTE + 1)).text, "> x");

        let stairs: String = (0..300)
            .map(|n| format!("{}{n}\n", ">".repeat(n)))
            .collect();
        for body in [
            format!("{}x", ">".repeat(60_000)),
            nested(30_000),
            format!("{}\n", ">".repeat(5_000)).repeat(12),
            stairs,
            format!("{}x", "- > ".repeat(15_000)),
            format!("{}x", "> 1. ".repeat(12_000)),
        ] {
            let blocks = parse(&body);
            assert!(depth(&blocks) <= DEEPEST_QUOTE);
            // Everything a client does with a body gets through it.
            names(&body);
            post_refs(&body);
            older_quotes(&body);
            excerpt(&body, 240, called);
            for open in [false, true] {
                let md = markdown_folded(&body, called, |_| open);
                markdown::to_mdast(&md, &parse_options()).expect("parses");
            }
        }
        // What is too deep to be a quote is still quoted: it tells nobody.
        let link = format!("nostr:{}", npub(&key()));
        let body = format!("{}{link}", "> ".repeat(DEEPEST_QUOTE + 5));
        assert!(names(&body).iter().all(|n| n.quoted));
        assert_eq!(names(&body).len(), 1);
    }

    /// Reading a post takes about as long as it is, whatever it holds. Each
    /// of these once took from seconds to minutes, on every sync.
    #[test]
    fn no_post_takes_forever() {
        for body in [
            "npub1".repeat(12_000),
            "nevent1".repeat(9_000),
            "nostr:npub1".repeat(6_000),
            format!("http://x{}", ")".repeat(60_000)),
            format!("http://x{}", ").]".repeat(20_000)),
            format!("{}{}", "*a ".repeat(10_000), "a** ".repeat(8_000)),
            "1. a\n5. b\n".repeat(6_000),
        ] {
            let start = std::time::Instant::now();
            names(&body);
            markdown(&body);
            // It takes well under a second, also on a slow machine.
            let took = start.elapsed().as_secs();
            assert!(took < 5, "{:?}… took {took} s", &body[..20]);
        }
    }

    #[test]
    fn numbers_show_as_typed() {
        let starts = |body: &str| -> Vec<(Option<u32>, usize)> {
            let of = |b: &Block| match b {
                Block::List { start, items } => (*start, items.len()),
                _ => panic!("{b:?}"),
            };
            parse(body).iter().map(of).collect()
        };
        assert_eq!(starts("3. c\n4. d"), [(Some(3), 2)]);
        // All the same is how Markdown leaves the counting to the reader.
        assert_eq!(starts("1. a\n1. b\n1. c"), [(Some(1), 3)]);
        // What counting would change starts anew.
        assert_eq!(starts("1. a\n3. c\n4. d"), [(Some(1), 1), (Some(3), 2)]);
        assert_eq!(
            starts("1. a\n2. b\n2. c\n3. d"),
            [(Some(1), 2), (Some(2), 2)]
        );
        assert_eq!(starts("1. a\n1. b\n2. c"), [(Some(1), 2), (Some(2), 1)]);
        assert_eq!(starts("0. a\n1. b"), [(Some(0), 2)]);
    }

    #[test]
    fn what_only_looks_like_a_list_is_text() {
        for body in [
            "-- \nEd",
            "-5 degrees",
            "*starred* word",
            "- ",
            "-",
            "- - -",
            "* * *",
            "+ for\n+ against",
            "1.5 million",
            "007. Bond",
            "1234567890. Too long",
            "1.",
            "    - indented by four",
        ] {
            assert!(
                !parse(body).iter().any(|b| matches!(b, Block::List { .. })),
                "{body:?}"
            );
        }
        assert_eq!(
            parse("```\n- code\n```"),
            vec![Block::Code {
                lang: None,
                text: "- code".into()
            }]
        );
    }

    #[test]
    fn mentions_in_lists_are_found_where_they_are() {
        let a = key();
        let link = format!("nostr:{}", npub(&a));
        let body = format!("- é {link}\n\t1. {link}\n> * {link}\n");
        let found = mentions(&body);
        assert_eq!(found.len(), 3);
        for (range, pubkey) in found {
            assert_eq!((&body[range], pubkey), (link.as_str(), a));
        }
        let quoted: Vec<bool> = names(&body).iter().map(|n| n.quoted).collect();
        assert_eq!(quoted, [false, false, true]);
    }

    #[test]
    fn markdown_escapes_everything_else() {
        assert_eq!(
            markdown("# hi <b>x</b> & 1."),
            "\\# hi \\<b\\>x\\<\\/b\\> \\& 1\\."
        );
        assert_eq!(markdown("a\nb\n\nc"), "a\\\nb\n\nc");
        assert_eq!(markdown("**a** *b*"), "**a** *b*");
        assert_eq!(markdown("*see https://x.org*"), "*see* <https://x.org>");
        assert_eq!(markdown("``a`b``"), "``a`b``");
        assert_eq!(markdown("`` `a ``"), "`` `a ``");
        assert_eq!(markdown("C:\\"), "C\\:\\\\");
        assert_eq!(markdown("> q\n>\n> r"), "> q\n>\n> r");
        assert_eq!(
            markdown("```\nhas ``` inside\n```"),
            "````\nhas ``` inside\n````"
        );
    }

    #[test]
    fn markdown_keeps_spacing() {
        assert_eq!(
            markdown("  two  spaces\tand tab"),
            "\u{a0}\u{a0}two \u{a0}spaces\u{a0}\u{a0}\u{a0}\u{a0}and tab"
        );
    }

    #[test]
    fn mentions_are_nostr_links_to_people() {
        let (a, b) = (key(), key());
        let line = format!("hi nostr:{} and nostr:{}!", npub(&a), nprofile(&b));
        assert_eq!(
            spans(&line),
            vec![
                text("hi "),
                Span::Mention(a),
                text(" and "),
                Span::Mention(b),
                text("!"),
            ]
        );
        // Bech32 may be all uppercase, and so may the scheme.
        let upper = format!("NOSTR:{}", npub(&a).to_uppercase());
        assert_eq!(spans(&upper), vec![Span::Mention(a)]);
    }

    #[test]
    fn other_nostr_links_are_text() {
        let a = npub(&key());
        // An event by its address rather than its id: an article, say.
        let address = Coordinate::new(Kind::LongFormTextNote, key())
            .identifier("macros")
            .to_bech32()
            .unwrap();
        // One wrong letter, whichever the random key ends in.
        let wrong = if a.ends_with('x') { 'z' } else { 'x' };
        let broken = format!("nostr:{}{wrong}", &a[..a.len() - 1]);
        for s in [
            format!("nostr:{address}"),
            format!("xnostr:{a}"),
            format!("npub: {a}"),
            broken,
            "nostr:".to_string(),
        ] {
            assert_eq!(spans(&s), vec![text(&s)], "{s}");
        }
        let code = format!("`nostr:{a}`");
        assert_eq!(spans(&code), vec![Span::Code(format!("nostr:{a}"))]);
    }

    fn post(n: u8) -> EventId {
        EventId::from_byte_array([n; 32])
    }

    #[test]
    fn links_to_posts_are_found_in_all_their_forms() {
        let (a, b) = (post(0xab), post(0xcd));
        let author = key();
        let relay = RelayUrl::parse("wss://relay.example.com").unwrap();
        let full = post_url(&a, &author);
        assert!(full.starts_with("nostr:nevent1"), "{full}");
        let with_relay = Nip19Event::new(b).relays([relay]).to_bech32().unwrap();
        let line = format!("see {full}, nostr:{with_relay} (nostr:{}).", note(&a));
        assert_eq!(
            spans(&line),
            vec![
                text("see "),
                Span::Post(a),
                text(", "),
                Span::Post(b),
                text(" ("),
                Span::Post(a),
                text(")."),
            ]
        );
        assert_eq!(spans(&full.to_uppercase()), vec![Span::Post(a)]);
        // Where each is, in quotes too, and who is said to have written it.
        let body = format!("> {full}\n\nno `{full}` here, but nostr:{with_relay}");
        let refs = post_refs(&body);
        assert_eq!(refs.len(), 2, "{refs:?}");
        assert_eq!(&body[refs[0].range.clone()], full);
        assert_eq!((refs[0].id, refs[0].author), (a, Some(author)));
        assert!(refs[0].quoted && !refs[1].quoted);
        assert_eq!((refs[1].id, refs[1].author), (b, None));
        assert_eq!(post_links(&body).len(), 2);
        // Nobody is named by one.
        assert!(names(&body).is_empty());
    }

    #[test]
    fn a_bare_link_to_a_post_is_text_until_written() {
        let id = note(&post(0xab));
        for before in ["", "see ", "(", "*"] {
            let line = format!("{before}{id}");
            let refs = post_refs(&line);
            assert_eq!(refs.len(), 1, "{line}");
            assert!(refs[0].bare);
            assert_eq!(&line[refs[0].range.clone()], id);
            assert!(post_links(&line).is_empty());
            assert!(!spans(&line).iter().any(|s| matches!(s, Span::Post(_))));
        }
        // Addresses, and what only looks like a link.
        let wrong = if id.ends_with('x') { 'z' } else { 'x' };
        for line in [
            format!("njump.me/{id}"),
            format!("https://njump.me/{id}"),
            format!("xnostr:{id}"),
            format!("x{id}"),
            format!("{}{wrong}", &id[..id.len() - 1]),
            "note1".to_string(),
            "nevent1 é".to_string(),
        ] {
            assert!(post_refs(&line).is_empty(), "{line}");
        }
    }

    #[test]
    fn links_to_posts_say_what_the_reader_has() {
        let a = post(0xab);
        let url = format!("nostr:{}", note(&a));
        let body = format!("*see* {}!", post_url(&a, &key()));
        assert_eq!(markdown(&body), format!("*see* [\\^abab]({url})\\!"));
        assert_eq!(linked_post(&url), Some(a));
        assert_eq!(linked_post(&post_url(&a, &key())), Some(a));
        assert_eq!(linked_post(&note(&a)), None, "bare");
        assert_eq!(linked_post(&format!("{url}?")), None);
        assert_eq!(linked_post(&mention_url(&key())), None);
        assert_eq!(mentioned(&url), None);
        // A subject can hold anything, and stays inside the link.
        let label = super::markdown(&body, |_| "a](http://x.org)\n[b".into());
        assert_eq!(
            label,
            format!("*see* [a\\]\\(http\\:\\/\\/x\\.org\\) \\[b]({url})\\!")
        );
        assert_eq!(excerpt(&body, 40, called), "see ^abab!");
    }

    /// The `note1…` of a post.
    fn note(id: &EventId) -> String {
        id.to_bech32().unwrap()
    }

    #[test]
    fn mentions_say_where_they_are() {
        let (a, b) = (key(), key());
        let (la, lb) = (
            format!("nostr:{}", npub(&a)),
            format!("nostr:{}", nprofile(&b)),
        );
        let body = format!("> é {la} wrote\n```\n{la} in code\n```\r\nthanks, {lb}.\n`{la}`");
        let found = mentions(&body);
        assert_eq!(found.len(), 2);
        assert_eq!(&body[found[0].0.clone()], la);
        assert_eq!(found[0].1, a);
        assert_eq!(&body[found[1].0.clone()], lb);
        assert_eq!(found[1].1, b);
        assert_eq!(
            name_mentions(&body, |pk| if *pk == a { "@a".into() } else { "@b".into() }),
            format!("> é @a wrote\n```\n{la} in code\n```\r\nthanks, @b.\n`{la}`")
        );
        assert_eq!(name_mentions("no one", |_| unreachable!()), "no one");
    }

    #[test]
    fn names_are_mentions_keys_and_at_words() {
        let (a, b) = (key(), key());
        let body = format!(
            "Hi @nooga, @gavr's idea; mail a@b.com, @{} and {}.\n\
             See nostr:{} or @. or @- and @x.y.\n\
             > @quoted nostr:{}\n\
             `@code {}`",
            npub(&a),
            npub(&b),
            npub(&a),
            npub(&b),
            npub(&a)
        );
        let names = names(&body);
        let got: Vec<(&str, bool, Named)> = names
            .iter()
            .map(|n| (&body[n.range.clone()], n.quoted, n.what.clone()))
            .collect();
        let (at_a, link_a, link_b) = (
            format!("@{}", npub(&a)),
            format!("nostr:{}", npub(&a)),
            format!("nostr:{}", npub(&b)),
        );
        assert_eq!(
            got,
            vec![
                ("@nooga", false, Named::At("nooga".into())),
                ("@gavr", false, Named::At("gavr".into())),
                (at_a.as_str(), false, Named::Key(a)),
                (npub(&b).as_str(), false, Named::Key(b)),
                (link_a.as_str(), false, Named::Link(a)),
                ("@x.y", false, Named::At("x.y".into())),
                ("@quoted", true, Named::At("quoted".into())),
                (link_b.as_str(), true, Named::Link(b)),
            ]
        );
        // Reading shows only the links as mentions.
        assert_eq!(mentions(&body).len(), 2);
    }

    #[test]
    fn mention_urls_go_both_ways() {
        let a = key();
        let url = mention_url(&a);
        assert_eq!(url, format!("nostr:{}", npub(&a)));
        assert_eq!(mentioned(&url), Some(a));
        assert_eq!(mentioned(&format!("nostr:{}", nprofile(&a))), Some(a));
        assert_eq!(mentioned(&format!("{url}.")), None);
        assert_eq!(mentioned("https://example.com"), None);
    }

    // --- Checked with the Markdown parser GPUI Kit's text view uses ----------

    use markdown::mdast::Node;

    /// The options GPUI Kit 1.1 parses with (GitHub-flavored Markdown and
    /// math), with HTML turned off as the GUI does.
    fn parse_options() -> markdown::ParseOptions {
        let mut options = markdown::ParseOptions::gfm();
        options.constructs.math_text = true;
        options.constructs.math_flow = true;
        options.constructs.html_flow = false;
        options.constructs.html_text = false;
        options
    }

    /// What a renderer would show: text with line breaks, the kinds of node
    /// it met, and the URLs of links.
    #[derive(Default)]
    struct Rendered {
        text: String,
        kinds: Vec<&'static str>,
        links: Vec<String>,
        /// The first number of each list, if it has numbers.
        starts: Vec<Option<u32>>,
    }

    fn walk(node: &Node, out: &mut Rendered) {
        let kind = match node {
            Node::Root(_) => "root",
            Node::Paragraph(_) => "paragraph",
            Node::Text(t) => {
                out.text.push_str(&t.value);
                "text"
            }
            Node::Break(_) => {
                out.text.push('\n');
                "break"
            }
            Node::Emphasis(_) => "emphasis",
            Node::Strong(_) => "strong",
            Node::InlineCode(c) => {
                out.text.push_str(&c.value);
                "code"
            }
            Node::Code(c) => {
                out.text.push_str(&c.value);
                "codeblock"
            }
            Node::Blockquote(_) => "quote",
            Node::Link(l) => {
                out.links.push(l.url.clone());
                "link"
            }
            Node::Html(_) => "HTML",
            Node::Heading(_) => "HEADING",
            Node::List(l) => {
                out.starts.push(l.start);
                "list"
            }
            Node::ListItem(i) => {
                assert_eq!(i.checked, None);
                "item"
            }
            Node::Table(_) | Node::TableRow(_) | Node::TableCell(_) => "TABLE",
            Node::ThematicBreak(_) => "RULE",
            Node::Image(_) => "IMAGE",
            Node::InlineMath(_) | Node::Math(_) => "MATH",
            Node::Delete(_) => "STRIKE",
            Node::FootnoteReference(_) | Node::FootnoteDefinition(_) => "FOOTNOTE",
            _ => "OTHER",
        };
        out.kinds.push(kind);
        if let Some(children) = node.children() {
            for (i, child) in children.iter().enumerate() {
                let between = matches!(
                    node,
                    Node::Root(_) | Node::Blockquote(_) | Node::List(_) | Node::ListItem(_)
                );
                if i > 0 && between {
                    out.text.push_str("\n\n");
                }
                walk(child, out);
            }
        }
    }

    fn render(body: &str) -> Rendered {
        let md = markdown(body);
        let tree = markdown::to_mdast(&md, &parse_options()).expect("parses");
        let mut out = Rendered::default();
        walk(&tree, &mut out);
        out.text = out.text.replace(NBSP, " ");
        out
    }

    fn urls_in(blocks: &[Block]) -> Vec<String> {
        let mut out = Vec::new();
        for block in blocks {
            match block {
                Block::Paragraph(lines) => {
                    for span in lines.iter().flatten() {
                        if let Span::Url(u) = span {
                            out.push(u.clone());
                        }
                    }
                }
                Block::Quote(inner) => out.extend(urls_in(inner)),
                Block::List { items, .. } => out.extend(items.iter().flat_map(|i| urls_in(i))),
                Block::Code { .. } => {}
            }
        }
        out
    }

    /// Bodies with no conventions in them (apart from bare URLs) show
    /// exactly as typed, whatever Markdown, HTML or math they seem to
    /// contain.
    #[test]
    fn markdown_renders_other_syntax_as_typed() {
        let bodies = [
            "<b>bold?</b> <img src=x onerror=alert(1)> <!-- comment -->",
            "<div>\nblock html\n</div>",
            "# Heading\n## Another\nSetext\n===",
            "+ one\n+ two",
            "in\n1984. Then\n2) two",
            "---\n***\n___",
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "[link](http://x.org) ![img](http://x.org/a.png) [ref][1]\n[1]: http://y.org",
            "~~strike~~ ~one~ $x^2$ and $$math$$ \\(paren\\)",
            "footnote[^1]\n[^1]: note",
            "_under_ __score__ snake_case_name",
            "&amp; &lt; &#65; &copy;",
            "\\* already \\escaped \\\\ backslash",
            "www.example.com and user@example.com",
            "+ [ ] task",
            "    indented four\n\tand a tab",
            "trailing backslash\\\nnext",
            "a  b   c",
            ":smile: @name #tag",
        ];
        for body in bodies {
            let r = render(body);
            let bad: Vec<_> = r
                .kinds
                .iter()
                .filter(|k| k.chars().all(|c| c.is_ascii_uppercase()))
                .collect();
            assert!(bad.is_empty(), "{body:?} became {bad:?}");
            // The only links are the bare URLs the body holds.
            assert_eq!(r.links, urls_in(&parse(body)), "{body:?}");
            let expected = body
                .lines()
                .map(|l| l.trim_end().replace('\t', "    "))
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(r.text, expected, "{body:?}");
        }
    }

    /// Keys, paths and names show as written, conventions included.
    #[test]
    fn literal_renders_as_typed() {
        let lines = [
            "npub1mwhxgcftadkv5zjc9eh9pgzffu5t3cg50am2tsw2c3jxqwjqj0fs8gk5rh",
            "/home/a_b/.local/share/kremvax/secret.key",
            "*em* **strong** `code` > quote <b>x</b> [l](http://x.org)",
            "https://x.org www.example.com user@example.com $x$ ~~s~~",
            "  two  spaces\tand a tab",
        ];
        for line in lines {
            let tree = markdown::to_mdast(&literal(line), &parse_options()).expect("parses");
            let mut r = Rendered::default();
            walk(&tree, &mut r);
            assert!(
                r.kinds
                    .iter()
                    .all(|k| ["root", "paragraph", "text"].contains(k)),
                "{line:?} became {:?}",
                r.kinds
            );
            assert_eq!(
                r.text.replace(NBSP, " "),
                line.replace('\t', "    "),
                "{line:?}"
            );
        }
    }

    #[test]
    fn markdown_renders_the_conventions() {
        let r = render(
            "Hi *you* and **all**, see https://x.org/a_b?c=(d).\n\n> quoted `code`\n\n```sh\necho <hi> *\n```",
        );
        let kinds: Vec<&str> = r.kinds.iter().copied().filter(|k| *k != "text").collect();
        assert_eq!(
            kinds,
            [
                "root",
                "paragraph",
                "emphasis",
                "strong",
                "link",
                "quote",
                "paragraph",
                "code",
                "codeblock"
            ]
        );
        assert_eq!(r.links, ["https://x.org/a_b?c=(d)"]);
        assert_eq!(
            r.text,
            "Hi you and all, see https://x.org/a_b?c=(d).\n\nquoted code\n\necho <hi> *"
        );
    }

    /// What a Markdown parser makes of a list is what [`parse`] did.
    #[test]
    fn markdown_renders_lists() {
        let kinds = |r: &Rendered| {
            let shown = |k: &&&str| !["text", "paragraph", "root"].contains(*k);
            r.kinds.iter().filter(shown).copied().collect::<Vec<_>>()
        };
        let r = render("Ask:\n- one\n  more\n  1. *in*\n\n- [ ] two\nEnd");
        assert_eq!(
            kinds(&r),
            ["list", "item", "break", "list", "item", "emphasis", "item"]
        );
        assert_eq!(r.starts, [None, Some(1)]);
        assert_eq!(r.text, "Ask:\n\none\nmore\n\nin\n\n[ ] two\n\nEnd");

        // Lists in a row stay apart, each with its own numbers.
        let r = render("1. a\n3. c\n7. g\n8. h\n- x\n9. i");
        assert_eq!(r.starts, [Some(1), Some(3), Some(7), None, Some(9)]);
        assert_eq!(kinds(&r).iter().filter(|k| **k == "item").count(), 6);

        // Quotes in lists, lists in quotes, and code with an empty line.
        let r = render("> - a\n>   > b\n> - c\n\n10. ```\n    x\n\n      y\n    ```\n11. z");
        assert_eq!(
            kinds(&r),
            [
                "quote",
                "list",
                "item",
                "quote",
                "item",
                "list",
                "item",
                "codeblock",
                "item"
            ]
        );
        assert_eq!(r.starts, [None, Some(10)]);
        assert_eq!(r.text, "a\n\nb\n\nc\n\nx\n\n  y\n\nz");

        // An item can start with what would be syntax, and stays text.
        let r = render("- # a\n- | b |\n- -- c\n- <b>");
        assert_eq!(kinds(&r), ["list", "item", "item", "item", "item"]);
        assert_eq!(r.text, "# a\n\n| b |\n\n-- c\n\n<b>");
    }

    #[test]
    fn markdown_links_mentions_by_name() {
        let a = key();
        let body = format!("*hi* nostr:{} and `nostr:{}`", npub(&a), npub(&a));
        let md = super::markdown(&body, |_| "@a]b\n[c ✓".to_string());
        let tree = markdown::to_mdast(&md, &parse_options()).expect("parses");
        let mut out = Rendered::default();
        walk(&tree, &mut out);
        assert_eq!(out.links, vec![mention_url(&a)]);
        assert_eq!(
            out.text.replace(NBSP, " "),
            format!("hi @a]b [c ✓ and nostr:{}", npub(&a))
        );
    }

    fn fold_all(body: &str) -> String {
        markdown_folded(body, |_| "@someone".into(), |_| false)
    }

    #[test]
    fn quotes_inside_quotes_fold_onto_the_line_that_says_whose() {
        let body = "carol wrote:\n> bob wrote:\n> > alice wrote:\n> > > 1\n> > > 2\n> > >\n> > > 3\n> > \n> > Four\n>\n> Five\n\nSix";
        assert_eq!(
            fold_all(body),
            "carol wrote\\:\n\n> bob wrote\\: [Show older quotes](kremvax-quote:0)\n>\n> Five\n\nSix"
        );
        // Opened, all of it is there, however deep.
        let open = markdown_folded(body, |_| String::new(), |n| n == 0);
        assert_eq!(
            open.replace(" [Hide older quotes](kremvax-quote:0)", ""),
            markdown(body)
        );
        assert_ne!(open, markdown(body));
    }

    #[test]
    fn each_folded_quote_has_its_number() {
        let old = "> > 1\n> > 2\n> > 3\n> > 4\n";
        let body = format!("{old}> Yes.\n{old}> No.\n");
        assert_eq!(
            fold_all(&body),
            "> [Show older quotes](kremvax-quote:0)\n>\n> Yes\\.\n>\n> \
             [Show older quotes](kremvax-quote:1)\n>\n> No\\."
        );
        let second = markdown_folded(&body, |_| String::new(), |n| n == 1);
        assert!(second.contains("[Show older quotes](kremvax-quote:0)"));
        assert!(second.contains("[Hide older quotes](kremvax-quote:1)\n>\n> > 1"));
        assert_eq!(folded("kremvax-quote:1"), Some(1));
        assert_eq!(folded("kremvax-quote:"), None);
        assert_eq!(folded("https://example.com"), None);
    }

    #[test]
    fn short_quotes_and_what_a_post_answers_stay() {
        // A question kept above its answer, as in a trimmed reply.
        let short = "bob wrote:\n> > Do you test macros?\n> Yes.\n\nHow?";
        assert_eq!(fold_all(short), markdown(short));
        // One long line counts as the lines it wraps to.
        let long = format!("> > {}\n> Yes.", "word ".repeat(80));
        assert!(fold_all(&long).contains("kremvax-quote:0"));
        // The quote itself stays, however long.
        let direct = "> 1\n> 2\n> 3\n> 4\n> 5\n\nYes.";
        assert_eq!(fold_all(direct), markdown(direct));
        // A post can't have such a link of its own.
        let forged = "kremvax-quote:0 [x](kremvax-quote:0)";
        assert_eq!(fold_all(forged), markdown(forged));
    }

    /// A body with each older quote replaced by `[…]`.
    fn cut(body: &str) -> String {
        let mut out = body.to_string();
        for range in older_quotes(body).into_iter().rev() {
            out.replace_range(range, "[…]");
        }
        out
    }

    #[test]
    fn older_quotes_say_what_to_replace() {
        // From the end of the line that says whose words they are, past an
        // empty line, however deep the quote goes.
        assert_eq!(
            cut(
                "carol wrote:\n> bob wrote:  \n>\n> > alice wrote:\n> > > 1\n> > > 2\n> > > 3\n> > > 4\n>\n> Five\n\nSix"
            ),
            "carol wrote:\n> bob wrote:[…]\n>\n> Five\n\nSix"
        );
        // Where nobody is named, the quote around it still shows.
        assert_eq!(
            cut("> > é\n> > 2\n> > 3\n> > 4\n> Yes.\n\nNo."),
            "> […]\n> Yes.\n\nNo."
        );
        assert_eq!(
            cut("> Hm.\r\n> > 1\r\n> > 2\r\n> > 3\r\n> > 4\r\n> Yes.\r\n"),
            "> Hm.\r\n> […]\r\n> Yes.\r\n"
        );
        // Not in code, not a short one, and not what the post answers.
        for body in [
            "> ```\n> > 1\n> > 2\n> > 3\n> > 4\n> ```",
            "> > 1\n> > 2\n> > 3\n> Yes.",
            "> 1\n> 2\n> 3\n> 4\n> 5",
            "",
        ] {
            assert_eq!(cut(body), body);
        }
    }

    #[test]
    fn older_quotes_are_those_that_fold() {
        let old = "> > 1\n> > 2\n> > 3\n> > 4\n";
        for body in [
            format!("{old}> Yes.\n{old}> No.\n"),
            format!("bob wrote:\n{old}>\n> > short\n> ok\n\n{old}"),
            format!("> alice wrote:\n> > > 1\n> > > 2\n> > > 3\n> > > 4\n> > ok\n{old}"),
            format!("> > {}\n> Yes.", "word ".repeat(80)),
            "> - bob wrote:\n>   > 1\n>   > 2\n>   > 3\n>   > 4\n> - ok\n> > - 1\n> > - 2\n> > - 3\n> >   4"
                .to_string(),
        ] {
            let links = fold_all(&body).matches("Show older quotes").count();
            assert_eq!(older_quotes(&body).len(), links, "{body}");
            assert!(links > 0);
        }
    }

    #[test]
    fn an_excerpt_is_what_the_author_wrote() {
        let of = |body: &str| excerpt(body, 240, |_| "@alice".into());
        assert_eq!(
            of("nooga wrote:\n> Hello Kremvax!\n>\n> This is very cool!\n\nHey nooga!\n\nThanks."),
            "Hey nooga! Thanks."
        );
        assert_eq!(of("Two\nlines   here"), "Two lines here");
        // Only what introduces a quote is left out.
        assert_eq!(
            of("See what I wrote:\n\nnothing"),
            "See what I wrote: nothing"
        );
        assert_eq!(of("I like this:\n> A line\n\nYes."), "I like this: Yes.");
        assert_eq!(of("bob writes:\n> Why?\n\nWhy *not*?"), "Why not?");
        assert_eq!(of("Try\n```lisp\n(car x)\n```"), "Try (car x)");
        assert_eq!(
            of("New:\n- *lists*\n  1. nested\n- likes\n\n3. c\n4. d"),
            "New: • lists 1. nested • likes 3. c 4. d"
        );
        let key = Keys::generate().public_key();
        assert_eq!(
            of(&format!("Ask {} first.", mention_url(&key))),
            "Ask @alice first."
        );
    }

    #[test]
    fn a_post_that_only_quotes_gives_its_quote() {
        let of = |body: &str| excerpt(body, 240, |_| String::new());
        assert_eq!(
            of("bob wrote:\n> alice wrote:\n> > Hi\n>\n> Hello"),
            "> Hello"
        );
        assert_eq!(of("> Only a quote."), "> Only a quote.");
        assert_eq!(of(""), "");
    }

    #[test]
    fn a_long_excerpt_is_cut() {
        let of = |body: &str| excerpt(body, 5, |_| String::new());
        assert_eq!(of("é é é"), "é é é");
        assert_eq!(of("é é é é"), "é é é…");
    }
}
