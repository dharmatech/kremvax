//! What `kremvax sync` shows while it runs: a line for each relay, kept up
//! to date in place, or with `--verbose`, a log of every question.

use std::io::{IsTerminal, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kremvax_client::asked::CheckQuestion;
use kremvax_client::progress::{Asked, Step};
use kremvax_client::{GroupName, Listener, Progress, RelayUrl};

use crate::traffic::seconds;
use crate::{clean, plural};

/// How often the lines are drawn again.
const TICK: Duration = Duration::from_millis(100);

/// The lines of a running sync, drawn by a thread of their own, so that the
/// clock goes on while the sync is busy.
pub struct Live {
    tell: Sender<Message>,
    thread: JoinHandle<()>,
}

enum Message {
    Progress(Progress),
    Stop,
}

impl Live {
    /// Start drawing, if standard output is a terminal that can go back up.
    pub fn start(relays: &[RelayUrl]) -> Option<Self> {
        let able = std::env::var("TERM").is_ok_and(|t| !t.is_empty() && t != "dumb");
        if !able || !std::io::stdout().is_terminal() {
            return None;
        }
        let (tell, hear) = mpsc::channel();
        let mut lines = Lines::new(relays, Instant::now());
        let thread = std::thread::spawn(move || {
            let mut drawn = 0;
            let mut next = Instant::now() + TICK;
            loop {
                let wait = next.saturating_duration_since(Instant::now());
                match hear.recv_timeout(wait) {
                    Ok(Message::Progress(p)) => lines.hear(p, Instant::now()),
                    Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        let now = Instant::now();
                        let text = lines.render(now, window_size());
                        drawn = draw(&text, drawn);
                        next = now + TICK;
                    }
                }
            }
            draw(&[], drawn);
        });
        Some(Self { tell, thread })
    }

    pub fn listener(&self) -> Listener {
        let tell = self.tell.clone();
        // It only fails once the thread has stopped.
        Listener::new(move |p| _ = tell.send(Message::Progress(p)))
    }

    /// Take the lines away again, for the summary to stand in their place.
    pub fn stop(self) {
        let _ = self.tell.send(Message::Stop);
        let _ = self.thread.join();
    }
}

/// Draw `lines` over the `before` lines drawn the last time, in one write.
/// Returns how many there are now. A terminal that is gone is no reason to
/// stop the sync.
fn draw(lines: &[String], before: usize) -> usize {
    let mut out = String::new();
    if before > 0 {
        out.push_str(&format!("\x1b[{before}A\r"));
    }
    for line in lines {
        out.push_str(line);
        out.push_str("\x1b[K\n");
    }
    // What is left of more lines than now.
    out.push_str("\x1b[J");
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    lines.len()
}

/// Columns and rows of the terminal.
pub fn window_size() -> (usize, usize) {
    #[cfg(unix)]
    if let Ok(size) = rustix::termios::tcgetwinsize(std::io::stdout())
        && size.ws_col > 0
        && size.ws_row > 0
    {
        return (size.ws_col.into(), size.ws_row.into());
    }
    (80, 24)
}

/// What the lines say.
struct Lines {
    started: Instant,
    relays: Vec<Line>,
    /// The relay whose turn it was last, when they are asked one after
    /// another. What it was asked stays on its line until another has its
    /// turn, so that the line doesn't flicker between two questions.
    current: usize,
    /// The widest text so far, so that the times stay where they are.
    widest: usize,
}

struct Line {
    url: RelayUrl,
    doing: Doing,
    /// Whether it was asked anything yet.
    asked: bool,
    /// Since when it has been connecting, or has owed an answer.
    since: Option<Instant>,
    /// Time spent waiting for it, as in the summary.
    waited: Duration,
    new: usize,
    duplicates: usize,
}

enum Doing {
    Connecting,
    NotReached,
    /// Connected, and nothing since.
    Nothing,
    /// In a short check, which asks all relays at once.
    Checking {
        /// How many questions there are, as far as is known.
        of: usize,
        asked: usize,
        answered: usize,
    },
    Asking(Asked),
    Offering,
}

impl Lines {
    fn new(relays: &[RelayUrl], now: Instant) -> Self {
        let line = |url: &RelayUrl| Line {
            url: url.clone(),
            doing: Doing::Connecting,
            asked: false,
            since: Some(now),
            waited: Duration::ZERO,
            new: 0,
            duplicates: 0,
        };
        Self {
            started: now,
            relays: relays.iter().map(line).collect(),
            current: 0,
            widest: 0,
        }
    }

    fn hear(&mut self, progress: Progress, now: Instant) {
        let Some(ix) = self.relays.iter().position(|l| l.url == progress.relay) else {
            return;
        };
        let in_check = match &progress.step {
            Step::Asking(asked) | Step::Answered { asked, .. } => asked.check.is_some(),
            Step::Checking { .. } => true,
            _ => false,
        };
        if !in_check {
            self.current = ix;
        }
        let line = &mut self.relays[ix];
        match progress.step {
            Step::Connecting => {}
            Step::Checking { questions } => {
                line.asked = true;
                line.doing = Doing::Checking {
                    of: questions,
                    asked: 0,
                    answered: 0,
                };
            }
            Step::Connected { problem, .. } => {
                line.since = None;
                line.doing = match problem {
                    None => Doing::Nothing,
                    Some(_) => Doing::NotReached,
                };
            }
            Step::Asking(question) => {
                // In a check, for the first of those not answered yet.
                line.since.get_or_insert(now);
                line.asked = true;
                match &mut line.doing {
                    Doing::Checking { of, asked, .. } if in_check => {
                        *asked += 1;
                        *of = (*of).max(*asked);
                    }
                    doing => *doing = Doing::Asking(question),
                }
            }
            Step::Offering => {
                line.since = Some(now);
                line.doing = Doing::Offering;
            }
            Step::Answered { took, .. } | Step::Offered { took, .. } => {
                if let (
                    true,
                    Doing::Checking {
                        asked, answered, ..
                    },
                ) = (in_check, &mut line.doing)
                {
                    *answered += 1;
                    if answered == asked {
                        line.waited += line.since.take().map_or(Duration::ZERO, |s| now - s);
                    }
                } else {
                    line.since = None;
                    line.waited += took;
                }
            }
            Step::Stored { new, duplicates } => {
                line.new += new;
                line.duplicates += duplicates;
            }
        }
    }

    /// The lines at `now`, for a terminal of `columns` and `rows`.
    fn render(&mut self, now: Instant, (columns, rows): (usize, usize)) -> Vec<String> {
        let mut table: Vec<[String; 3]> = Vec::new();
        for (ix, line) in self.relays.iter().enumerate() {
            let time = line.waited + line.since.map_or(Duration::ZERO, |s| now - s);
            let time = match line.doing {
                Doing::Nothing | Doing::NotReached => String::new(),
                _ => format!("{} s", seconds(time)),
            };
            table.push([line.url.to_string(), line.text(ix == self.current), time]);
        }
        // All of them must fit, with the last line and the cursor below it:
        // what has scrolled away can't be drawn over.
        let room = rows.saturating_sub(2).clamp(1, table.len().max(1));
        let first = (self.current + 1).saturating_sub(room);
        table = table.into_iter().skip(first).take(room).collect();
        let so_far = format!("{} s", seconds(now - self.started));
        table.push(["So far".to_string(), String::new(), so_far]);

        let width = |i: usize| table.iter().map(|r| r[i].chars().count()).max();
        let (names, times) = (width(0).unwrap_or(0), width(2).unwrap_or(0));
        self.widest = self.widest.max(width(1).unwrap_or(0));
        // A line that wraps would be two, so leave the last column free too.
        let columns = columns.saturating_sub(1);
        let middle = self.widest.min(columns.saturating_sub(names + times + 4));
        table
            .iter()
            .map(|[name, text, time]| {
                let text: String = text.chars().take(middle).collect();
                let line = format!("{name:names$}  {text:middle$}  {time:>times$}");
                line.trim_end().chars().take(columns).collect()
            })
            .collect()
    }
}

impl Line {
    fn text(&self, current: bool) -> String {
        match &self.doing {
            Doing::Connecting => "connecting".to_string(),
            Doing::NotReached => "not reached".to_string(),
            Doing::Checking { of, answered, .. } if answered < of => {
                format!("checking, {answered} of {of} answered")
            }
            // What came is stored once all relays have answered.
            Doing::Checking { .. } if self.new + self.duplicates == 0 => "checked".to_string(),
            Doing::Asking(asked) if current || self.since.is_some() => match &asked.group {
                Some(g) => format!("group {} of {}: {}", g.number, g.of, asked.question.label()),
                None => asked.question.label().to_string(),
            },
            Doing::Offering if current || self.since.is_some() => "sending".to_string(),
            _ if !self.asked => "waiting its turn".to_string(),
            _ => format!("{} new, {} already here", self.new, self.duplicates),
        }
    }
}

/// Print each step of a sync on a line of its own, as it ends.
pub fn log(relays: &[RelayUrl], groups: &[GroupName]) -> Listener {
    println!(
        "kremvax {}, {}, {}",
        env!("CARGO_PKG_VERSION"),
        plural(relays.len(), "relay"),
        plural(groups.len(), "group"),
    );
    println!();
    let columns = Columns::new(relays, groups);
    println!("{}", columns.heading());
    let started = Instant::now();
    Listener::new(move |p| {
        if let Some(line) = columns.line(&p, started.elapsed()) {
            // No reason to stop the sync, if nobody reads on.
            let _ = writeln!(std::io::stdout(), "{line}");
        }
    })
}

/// How wide the columns of the log are.
struct Columns {
    relay: usize,
    group: usize,
}

/// The longest label of a question: `check: your threads`.
const ASKED_FOR: usize = 19;

/// What a question asked for, in the log.
fn asked_for(asked: &Asked) -> &'static str {
    match asked.check {
        None => asked.question.label(),
        Some(CheckQuestion::RepliesToYou) => "check: replies",
        Some(CheckQuestion::YourThreads) => "check: your threads",
        Some(CheckQuestion::LikesOfYours) => "check: your likes",
        Some(CheckQuestion::Posts) => "check: posts",
        Some(CheckQuestion::Likes) => "check: likes",
        Some(CheckQuestion::Threads) => "check: threads",
        Some(CheckQuestion::TrustLists) => "check: trust lists",
        Some(CheckQuestion::Profiles) => "check: profiles",
    }
}

impl Columns {
    fn new(relays: &[RelayUrl], groups: &[GroupName]) -> Self {
        let relays = relays.iter().map(|r| host(r).chars().count());
        let groups = groups.iter().map(|g| g.as_str().chars().count());
        Self {
            relay: relays.max().unwrap_or(0).max("RELAY".len()),
            group: groups.max().unwrap_or(0).max("GROUP".len()),
        }
    }

    fn heading(&self) -> String {
        self.row(["AT", "RELAY", "ASKED FOR", "GROUP", "ITEMS", "SECONDS"])
    }

    fn row(&self, [at, relay, what, group, items, took]: [&str; 6]) -> String {
        let (r, g) = (self.relay, self.group);
        let line =
            format!("{at:>6}  {relay:r$}  {what:ASKED_FOR$}  {group:g$}  {items:>5}  {took:>7}");
        line.trim_end().to_string()
    }

    /// The line for a step that has ended, `at` this time into the sync.
    fn line(&self, progress: &Progress, at: Duration) -> Option<String> {
        let at = seconds(at);
        let relay = host(&progress.relay);
        let row = |what: &str, group: &str, items: &str, took: &Duration| {
            self.row([&at, &relay, what, group, items, &seconds(*took)])
        };
        let (mut line, problem) = match &progress.step {
            Step::Connecting | Step::Checking { .. } | Step::Asking(_) | Step::Offering => {
                return None;
            }
            Step::Connected { took, problem } => {
                let what = match problem {
                    None => "(connected)",
                    Some(_) => "(not reached)",
                };
                (row(what, "", "", took), problem)
            }
            Step::Answered {
                asked,
                items,
                took,
                problem,
            } => {
                let group = asked.group.as_ref().map_or("", |g| g.name.as_str());
                let what = asked_for(asked);
                (row(what, group, &items.to_string(), took), problem)
            }
            Step::Stored { new: 0, .. } => return None,
            Step::Stored { new, .. } => {
                let what = format!("{new} new");
                (self.row([&at, &relay, &what, "", "", ""]), &None)
            }
            Step::Offered { took, problem } => {
                let what = match problem {
                    None => "(item sent)",
                    Some(_) => "(not taken)",
                };
                (row(what, "", "", took), problem)
            }
        };
        if let Some(why) = problem {
            line.push_str("  ");
            line.push_str(&clean(why));
        }
        Some(line)
    }
}

/// A relay without the `wss://` nearly all of them have.
fn host(relay: &RelayUrl) -> String {
    let url = relay.to_string();
    url.strip_prefix("wss://").unwrap_or(&url).to_string()
}

#[cfg(test)]
mod tests {
    use kremvax_client::progress::InGroup;
    use kremvax_client::traffic::Question;

    use super::*;

    const WIDE: (usize, usize) = (100, 30);

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn asked(question: Question, number: usize) -> Asked {
        Asked {
            question,
            check: None,
            group: Some(InGroup {
                name: GroupName::parse("comp.lang.lisp").unwrap(),
                number,
                of: 7,
            }),
        }
    }

    fn answered(took: u64, problem: Option<&str>) -> Step {
        Step::Answered {
            asked: asked(Question::Likes, 4),
            items: 3,
            took: ms(took),
            problem: problem.map(str::to_string),
        }
    }

    fn checking(check: CheckQuestion) -> Asked {
        Asked {
            question: Question::ShortCheck,
            check: Some(check),
            group: None,
        }
    }

    fn checked(check: CheckQuestion, took: u64) -> Step {
        Step::Answered {
            asked: checking(check),
            items: 0,
            took: ms(took),
            problem: None,
        }
    }

    fn connected(problem: Option<&str>) -> Step {
        Step::Connected {
            took: ms(700),
            problem: problem.map(str::to_string),
        }
    }

    #[test]
    fn each_relay_has_a_line_that_says_what_it_is_doing() {
        let start = Instant::now();
        let at = |t: u64| start + ms(t);
        let relays = [relay("one"), relay("two"), relay("three")];
        let mut lines = Lines::new(&relays, start);
        assert_eq!(
            lines.render(at(300), WIDE),
            [
                "wss://one.example    connecting  0.3 s",
                "wss://two.example    connecting  0.3 s",
                "wss://three.example  connecting  0.3 s",
                "So far                           0.3 s",
            ]
        );

        let mut hear = |t: u64, ix: usize, step: Step| {
            let relay = relays[ix].clone();
            lines.hear(Progress { relay, step }, at(t));
        };
        hear(500, 2, connected(Some("no")));
        hear(700, 0, connected(None));
        hear(700, 1, connected(None));
        // Something is sent to both, which isn't a turn yet.
        for ix in [0, 1] {
            hear(800, ix, Step::Offering);
        }
        for ix in [0, 1] {
            let (took, problem) = (ms(200), None);
            hear(1_000, ix, Step::Offered { took, problem });
        }
        hear(1_000, 0, Step::Asking(asked(Question::Likes, 4)));
        // The clock of the relay that owes an answer goes on.
        assert_eq!(
            lines.render(at(3_000), WIDE),
            [
                "wss://one.example    group 4 of 7: likes  2.2 s",
                "wss://two.example    waiting its turn     0.2 s",
                "wss://three.example  not reached",
                "So far                                    3.0 s",
            ]
        );

        let mut hear = |t: u64, ix: usize, step: Step| {
            let relay = relays[ix].clone();
            lines.hear(Progress { relay, step }, at(t));
        };
        hear(3_000, 0, answered(2_000, None));
        let (new, duplicates) = (2, 38);
        hear(3_000, 0, Step::Stored { new, duplicates });
        // Between two questions, it stays as it was, and its clock stops.
        assert_eq!(
            lines.render(at(3_500), WIDE)[0],
            "wss://one.example    group 4 of 7: likes  2.2 s"
        );
        let question = Question::RepliesToYou;
        let group = None;
        let step = Step::Asking(Asked {
            question,
            check: None,
            group,
        });
        let relay = relays[1].clone();
        lines.hear(Progress { relay, step }, at(3_500));
        assert_eq!(
            lines.render(at(4_500), WIDE)[..2],
            [
                "wss://one.example    2 new, 38 already here  2.2 s",
                "wss://two.example    replies to you          1.2 s",
            ]
        );
    }

    /// In a check all relays are busy at once, so each line keeps to its own
    /// relay, and nothing flickers between two questions.
    #[test]
    fn in_a_check_every_line_says_how_far_it_is() {
        let start = Instant::now();
        let at = |t: u64| start + ms(t);
        let relays = [relay("one"), relay("two")];
        let mut lines = Lines::new(&relays, start);
        let hear = |lines: &mut Lines, t: u64, ix: usize, step: Step| {
            let relay = relays[ix].clone();
            lines.hear(Progress { relay, step }, at(t));
        };
        for ix in [0, 1] {
            hear(&mut lines, 1_000, ix, connected(None));
            hear(&mut lines, 1_000, ix, Step::Checking { questions: 3 });
            let question = checking(CheckQuestion::Posts);
            hear(&mut lines, 1_000, ix, Step::Asking(question));
        }
        hear(&mut lines, 1_200, 0, checked(CheckQuestion::Posts, 200));
        assert_eq!(
            lines.render(at(1_500), WIDE),
            [
                "wss://one.example  checking, 1 of 3 answered  0.2 s",
                "wss://two.example  checking, 0 of 3 answered  0.5 s",
                "So far                                        1.5 s",
            ]
        );
        // One of them has more to tell, which takes one question more.
        for n in 0..3 {
            let question = checking(CheckQuestion::Likes);
            hear(&mut lines, 1_500 + n * 100, 0, Step::Asking(question));
            if n == 2 {
                let drawn = lines.render(at(1_700), WIDE);
                assert!(drawn[0].contains("checking, 3 of 4 answered"), "{drawn:?}");
            }
            let answer = checked(CheckQuestion::Likes, 100);
            hear(&mut lines, 1_600 + n * 100, 0, answer);
        }
        let drawn = lines.render(at(3_000), WIDE);
        assert!(drawn[0].contains("  checked  "), "{drawn:?}");
        // The time is that of the clock, however many were open at once.
        assert!(drawn[0].contains("0.5 s"), "{drawn:?}");
        // Once everything is stored, it says what came.
        let (new, duplicates) = (2, 1);
        hear(&mut lines, 3_000, 0, Step::Stored { new, duplicates });
        assert!(lines.render(at(3_000), WIDE)[0].contains("2 new, 1 already here"));
        // Then the groups, one relay after another.
        let question = asked(Question::Likes, 4);
        hear(&mut lines, 3_000, 1, Step::Asking(question));
        let drawn = lines.render(at(3_000), WIDE);
        assert!(drawn[0].contains("2 new, 1 already here"), "{drawn:?}");
        assert!(drawn[1].contains("group 4 of 7: likes"), "{drawn:?}");
    }

    /// The questions of a check go out together. What is waited for is the
    /// time until the last is answered, and not all of them added up.
    #[test]
    fn questions_asked_together_are_waited_for_once() {
        let start = Instant::now();
        let at = |t: u64| start + ms(t);
        let relays = [relay("one")];
        let mut lines = Lines::new(&relays, start);
        let hear = |lines: &mut Lines, t: u64, step: Step| {
            let relay = relays[0].clone();
            lines.hear(Progress { relay, step }, at(t));
        };
        hear(&mut lines, 1_000, connected(None));
        hear(&mut lines, 1_000, Step::Checking { questions: 8 });
        for question in CheckQuestion::ALL {
            hear(&mut lines, 1_000, Step::Asking(checking(question)));
        }
        for (n, question) in (1..).zip(CheckQuestion::ALL) {
            let t = 1_000 + n * 100;
            hear(&mut lines, t, checked(question, n * 100));
        }
        for t in [1_800, 5_000] {
            let drawn = lines.render(at(t), WIDE);
            assert_eq!(drawn[0], "wss://one.example  checked  0.8 s");
        }
    }

    /// Each line must be one line of the terminal, and all of them must be
    /// on it, or drawing over them would go wrong.
    #[test]
    fn the_lines_fit_the_terminal() {
        let start = Instant::now();
        let relays: Vec<RelayUrl> = (1..=40).map(|n| relay(&format!("relay{n}"))).collect();
        let mut lines = Lines::new(&relays, start);
        for (relay, at) in relays.iter().zip(0..) {
            let relay = relay.clone();
            let step = match at {
                30 => Step::Asking(asked(Question::Likes, 4)),
                _ => connected(None),
            };
            lines.hear(Progress { relay, step }, start);
        }
        lines.current = 30;
        for columns in [1, 10, 30, 40, 50, 100] {
            for rows in [1, 2, 3, 10, 24, 60] {
                let drawn = lines.render(start, (columns, rows));
                assert!(drawn.iter().all(|l| l.chars().count() < columns.max(2)));
                assert!(drawn.len() < rows.max(3), "{} in {rows}", drawn.len());
                // The one being asked is always there.
                if columns >= 50 {
                    assert!(drawn.iter().any(|l| l.starts_with("wss://relay31.example")));
                }
            }
        }
        // What is cut is the text, not the time.
        let drawn = lines.render(start, (40, 3));
        assert_eq!(drawn[0], "wss://relay31.example  group 4 o  0.0 s");
    }

    #[test]
    fn the_log_has_a_line_for_each_step_that_ended() {
        let relays = [relay("one"), RelayUrl::parse("ws://127.0.0.1:7").unwrap()];
        let groups = ["comp.lang.lisp", "test.kremvax"].map(|g| GroupName::parse(g).unwrap());
        let columns = Columns::new(&relays, &groups);
        let line = |ix: usize, step: Step| {
            let relay = relays[ix].clone();
            columns.line(&Progress { relay, step }, ms(14_200))
        };
        for step in [
            Step::Connecting,
            Step::Checking { questions: 8 },
            Step::Asking(asked(Question::Likes, 4)),
            Step::Offering,
            Step::Stored {
                new: 0,
                duplicates: 3,
            },
        ] {
            assert_eq!(line(0, step), None);
        }
        let took = ms(400);
        let problem = Some("blocked: no\u{1b}[31m".to_string());
        let said = [
            line(1, connected(None)),
            line(0, connected(Some("could not connect: no"))),
            line(0, checked(CheckQuestion::YourThreads, 300)),
            line(0, answered(900, None)),
            line(0, answered(900, Some("refused"))),
            line(
                0,
                Step::Stored {
                    new: 2,
                    duplicates: 1,
                },
            ),
            line(0, Step::Offered { took, problem }),
        ];
        let log = [vec![Some(columns.heading())], said.to_vec()].concat();
        let log: Vec<String> = log.into_iter().flatten().collect();
        assert_eq!(
            log,
            [
                "    AT  RELAY             ASKED FOR            GROUP           ITEMS  SECONDS",
                "  14.2  ws://127.0.0.1:7  (connected)                                     0.7",
                "  14.2  one.example       (not reached)                                   0.7  could not connect: no",
                "  14.2  one.example       check: your threads                      0      0.3",
                "  14.2  one.example       likes                comp.lang.lisp      3      0.9",
                "  14.2  one.example       likes                comp.lang.lisp      3      0.9  refused",
                "  14.2  one.example       2 new",
                "  14.2  one.example       (not taken)                                     0.4  blocked: no[31m",
            ]
        );
    }
}
