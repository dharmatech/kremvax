//! GUI spike: the sample thread rendered with GPUI Kit.
//!
//! Usage:
//!   gui-gpui [--replies N] [--scroll PX] [--collapse-depth D] [--bench]
//!
//! --bench  scrolls through the whole thread, prints frame timings, exits.
//!
//! Environment: KREMVAX_STEP=PX sets the bench scroll step;
//! KREMVAX_DEBUG=1 prints the scroll position each bench frame.
//!
//! GPUI cannot capture its own window on Linux, so screenshots are taken from
//! outside (see spikes/capture-x11.py).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{ActiveTheme, Sizable, Theme, ThemeMode, h_flex, v_flex};
use gpui_kit::*;
use sample_thread::{AUTHORS, SampleThread, age_label};

const INDENT: f32 = 22.0;
const MAX_BODY_WIDTH: f32 = 720.0;

#[derive(Default, Clone)]
struct Args {
    replies: usize,
    scroll: f32,
    collapse_depth: Option<usize>,
    bench: bool,
}

fn parse_args() -> Args {
    let mut args = Args {
        replies: 300,
        ..Default::default()
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--replies" => args.replies = it.next().and_then(|v| v.parse().ok()).unwrap_or(300),
            "--scroll" => args.scroll = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            "--collapse-depth" => args.collapse_depth = it.next().and_then(|v| v.parse().ok()),
            "--bench" => args.bench = true,
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    args
}

fn author_color(author: &str) -> Hsla {
    const PALETTE: [u32; 6] = [0x3b6ea8, 0xc05a3a, 0x4a8f5c, 0x8a5aa8, 0xb08a2a, 0x3a8f96];
    let i = AUTHORS.iter().position(|a| *a == author).unwrap_or(0);
    rgb(PALETTE[i % PALETTE.len()]).into()
}

fn visible_posts(thread: &SampleThread, collapsed: &HashSet<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < thread.posts.len() {
        out.push(i);
        if collapsed.contains(&i) {
            i += thread.posts[i].descendants;
        }
        i += 1;
    }
    out
}

struct Bench {
    step: Pixels,
    last: Option<Instant>,
    intervals: Vec<Duration>,
    last_top: Option<(usize, Pixels)>,
    stalled: usize,
    started: Instant,
}

struct ThreadView {
    thread: Rc<SampleThread>,
    collapsed: Rc<HashSet<usize>>,
    visible: Rc<Vec<usize>>,
    list: ListState,
    bench: Option<Bench>,
    initial_scroll: Option<f32>,
}

impl ThreadView {
    fn new(thread: SampleThread, args: &Args) -> Self {
        let collapsed: HashSet<usize> = match args.collapse_depth {
            Some(d) => thread
                .posts
                .iter()
                .enumerate()
                .filter(|(_, p)| p.depth == d && p.descendants > 0)
                .map(|(i, _)| i)
                .collect(),
            None => HashSet::new(),
        };
        let visible = visible_posts(&thread, &collapsed);
        let list = ListState::new(visible.len(), ListAlignment::Top, px(400.));
        // Without a hint, rows that haven't been laid out count as zero height,
        // so a programmatic scroll jumps straight past them.
        list.reset_with_uniform_height(visible.len(), px(124.));
        let posts = thread.posts.len() as f32;
        Self {
            thread: Rc::new(thread),
            collapsed: Rc::new(collapsed),
            visible: Rc::new(visible),
            list,
            // Same pace as the egui bench: about 900 frames for the whole
            // thread, at least 40 px per frame (posts average about 124 px).
            bench: args.bench.then(|| Bench {
                step: px(std::env::var("KREMVAX_STEP")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or((posts * 124.0 / 900.0).max(40.0))),
                last: None,
                intervals: Vec::new(),
                last_top: None,
                stalled: 0,
                started: Instant::now(),
            }),
            initial_scroll: (args.scroll > 0.0).then_some(args.scroll),
        }
    }

    fn toggle(&mut self, post: usize, cx: &mut Context<Self>) {
        let Some(row) = self.visible.iter().position(|p| *p == post) else {
            return;
        };
        let before = self.visible.len();
        let mut collapsed = (*self.collapsed).clone();
        if !collapsed.remove(&post) {
            collapsed.insert(post);
        }
        let visible = visible_posts(&self.thread, &collapsed);
        let after = visible.len();
        // Keep measured heights for every row that stays.
        if after < before {
            self.list.splice(row + 1..row + 1 + (before - after), 0);
        } else {
            self.list.splice(row + 1..row + 1, after - before);
        }
        self.collapsed = Rc::new(collapsed);
        self.visible = Rc::new(visible);
        cx.notify();
    }

    fn run_bench(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = &mut self.bench else { return };
        let now = Instant::now();
        if let Some(last) = bench.last {
            bench.intervals.push(now - last);
        }
        bench.last = Some(now);

        let top = self.list.logical_scroll_top();
        let top = (top.item_ix, top.offset_in_item);
        if std::env::var_os("KREMVAX_DEBUG").is_some() {
            eprintln!("frame {} top {:?}", bench.intervals.len(), top);
        }
        if bench.last_top == Some(top) {
            bench.stalled += 1;
        } else {
            bench.stalled = 0;
        }
        bench.last_top = Some(top);

        if bench.stalled >= 3 && bench.intervals.len() > 10 {
            report(bench);
            cx.quit();
            return;
        }
        self.list.scroll_by(bench.step);
        window.request_animation_frame();
    }
}

fn file_image(uri: &SharedUri) -> ImageSource {
    let s = uri.as_ref();
    ImageSource::from(PathBuf::from(s.strip_prefix("file://").unwrap_or(s)))
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(offset) = self.initial_scroll.take() {
            self.list.scroll_by(px(offset));
        }
        self.run_bench(window, cx);

        let theme = cx.theme();
        let (border, muted, fg, bg) = (
            theme.border,
            theme.muted_foreground,
            theme.foreground,
            theme.background,
        );
        let entity = cx.entity();
        let thread = self.thread.clone();
        let visible = self.visible.clone();
        let collapsed = self.collapsed.clone();

        let path = thread.group.split('.').collect::<Vec<_>>().join(" › ");
        let header = v_flex()
            .px_4()
            .py_3()
            .gap_1()
            .border_b_1()
            .border_color(border)
            .child(div().text_sm().text_color(muted).child(path))
            .child(div().text_xl().child(thread.subject.clone()))
            .child(div().text_sm().text_color(muted).child(format!(
                "{} posts, {} shown",
                thread.posts.len(),
                visible.len()
            )));

        let rows = list(self.list.clone(), move |row, _window, _cx| {
            let ix = visible[row];
            let post = &thread.posts[ix];
            let color = author_color(post.author);

            let toggle = if post.descendants > 0 {
                let label = if collapsed.contains(&ix) {
                    format!("▸ {}", post.descendants)
                } else {
                    "▾".to_string()
                };
                let entity = entity.clone();
                Button::new(("toggle", ix))
                    .ghost()
                    .xsmall()
                    .label(label)
                    .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.toggle(ix, cx)))
                    .into_any_element()
            } else {
                div().w(px(24.)).into_any_element()
            };

            let initial = post
                .author
                .chars()
                .next()
                .unwrap_or('?')
                .to_ascii_uppercase()
                .to_string();
            let avatar = div()
                .size(px(20.))
                .flex_shrink_0()
                .rounded_full()
                .bg(color)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(white())
                .child(initial);

            let mut meta = h_flex()
                .gap_2()
                .child(toggle)
                .child(avatar)
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(post.author),
                )
                .child(div().text_color(muted).child(age_label(post.age_secs)));
            if let Some(subject) = &post.subject {
                meta = meta.child(div().italic().text_color(muted).child(subject.clone()));
            }

            let content = v_flex()
                .flex_1()
                .min_w_0()
                .max_w(px(MAX_BODY_WIDTH))
                .gap_1()
                .pb(px(12.))
                .child(meta)
                .child(
                    TextView::markdown(("post", ix), post.body.clone())
                        .selectable(true)
                        .image_source(file_image),
                );

            // One gutter column per ancestor level, each with a guide line.
            let mut line = div().flex().flex_row().w_full().px_4();
            for _ in 0..post.depth {
                line = line.child(
                    div().w(px(INDENT)).flex_shrink_0().child(
                        div()
                            .ml(px(INDENT / 2.))
                            .h_full()
                            .border_l_1()
                            .border_color(border),
                    ),
                );
            }
            line.child(content).into_any_element()
        });

        v_flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(header)
            .child(div().flex_1().min_h_0().child(rows.size_full()))
    }
}

fn report(bench: &Bench) {
    let mut ms: Vec<f64> = bench
        .intervals
        .iter()
        .map(|d| d.as_secs_f64() * 1000.0)
        .collect();
    ms.sort_by(f64::total_cmp);
    let avg = ms.iter().sum::<f64>() / ms.len() as f64;
    let p95 = ms[(ms.len() as f64 * 0.95) as usize];
    let median = ms[ms.len() / 2];
    let slow = ms.iter().filter(|m| **m > median * 1.5).count();
    println!(
        "gpui bench: {} frames in {:.1}s | frame interval avg {avg:.1} ms, p95 {p95:.1} ms, \
         max {:.1} ms, dropped (over 1.5x median): {slow} | rss {} MB",
        ms.len(),
        bench.started.elapsed().as_secs_f64(),
        ms.last().copied().unwrap_or(0.0),
        rss_mb()
    );
}

fn rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

fn main() {
    let args = parse_args();
    let image = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/diagram.png");
    let image = image.canonicalize().unwrap_or(image);
    let built = Instant::now();
    let thread = sample_thread::build(args.replies, &image);
    println!(
        "built sample thread: {} posts in {:?}",
        thread.posts.len(),
        built.elapsed()
    );

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Kremvax spike (GPUI Kit)".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |_, cx| {
            cx.new(|_| ThreadView::new(thread, &args))
        })
        .detach_and_log_err(cx);
    });
}
