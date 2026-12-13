//! GUI spike: the sample thread rendered with egui.
//!
//! Usage:
//!   gui-egui [--replies N] [--scroll PX] [--screenshot out.png] [--bench]
//!
//! --screenshot  saves the window to a PNG after it settles, then exits.
//! --bench       scrolls through the whole thread, prints frame timings, exits.
//! --collapse-depth D  starts with every post at depth D collapsed.
//! --naive       lays out every post on every frame (no virtualization).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, RichText, Sense, Stroke, Vec2, pos2, vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use sample_thread::{AUTHORS, SampleThread, age_label};

const INDENT: f32 = 22.0;
const MAX_BODY_WIDTH: f32 = 720.0;

#[derive(Default)]
struct Args {
    replies: usize,
    scroll: f32,
    screenshot: Option<PathBuf>,
    bench: bool,
    collapse_depth: Option<usize>,
    naive: bool,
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
            "--screenshot" => args.screenshot = it.next().map(PathBuf::from),
            "--bench" => args.bench = true,
            "--naive" => args.naive = true,
            "--collapse-depth" => args.collapse_depth = it.next().and_then(|v| v.parse().ok()),
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    args
}

fn author_color(author: &str) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(0x3b, 0x6e, 0xa8),
        Color32::from_rgb(0xc0, 0x5a, 0x3a),
        Color32::from_rgb(0x4a, 0x8f, 0x5c),
        Color32::from_rgb(0x8a, 0x5a, 0xa8),
        Color32::from_rgb(0xb0, 0x8a, 0x2a),
        Color32::from_rgb(0x3a, 0x8f, 0x96),
    ];
    let i = AUTHORS.iter().position(|a| *a == author).unwrap_or(0);
    PALETTE[i % PALETTE.len()]
}

struct Bench {
    offset: f32,
    last: Option<Instant>,
    intervals: Vec<Duration>,
    ui_times: Vec<Duration>,
    started: Instant,
}

struct ThreadApp {
    thread: SampleThread,
    collapsed: HashSet<usize>,
    cache: CommonMarkCache,
    frames: u64,
    initial_scroll: Option<f32>,
    screenshot: Option<PathBuf>,
    screenshot_done: Arc<Mutex<bool>>,
    bench: Option<Bench>,
    last_ui_time: Duration,
    /// Measured height of each post, or 0 if not laid out yet.
    heights: Vec<f32>,
    naive: bool,
}

impl ThreadApp {
    fn post_ui(&mut self, ui: &mut egui::Ui, i: usize) {
        let post = &self.thread.posts[i];
        let depth = post.depth;
        let gutter = depth as f32 * INDENT;

        let response = ui.horizontal_top(|ui| {
            ui.add_space(gutter);
            ui.vertical(|ui| {
                ui.set_max_width(MAX_BODY_WIDTH);
                // Header: toggle, avatar, author, age, drifted subject.
                ui.horizontal(|ui| {
                    if post.descendants > 0 {
                        let collapsed = self.collapsed.contains(&i);
                        let label = if collapsed {
                            format!("▸ {}", post.descendants)
                        } else {
                            "▾".to_string()
                        };
                        if ui.small_button(label).clicked() {
                            if collapsed {
                                self.collapsed.remove(&i);
                            } else {
                                self.collapsed.insert(i);
                            }
                        }
                    } else {
                        ui.add_space(20.0);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    let color = author_color(post.author);
                    ui.painter().circle_filled(rect.center(), 10.0, color);
                    let initial = post
                        .author
                        .chars()
                        .next()
                        .unwrap_or('?')
                        .to_ascii_uppercase();
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        initial,
                        FontId::proportional(12.0),
                        Color32::WHITE,
                    );
                    ui.label(RichText::new(post.author).strong().color(color));
                    ui.label(RichText::new(age_label(post.age_secs)).weak());
                    if let Some(subject) = &post.subject {
                        ui.label(RichText::new(subject).italics().weak());
                    }
                });
                ui.push_id(i, |ui| {
                    CommonMarkViewer::new().max_image_width(Some(520)).show(
                        ui,
                        &mut self.cache,
                        &post.body,
                    );
                });
            });
        });

        // Guide lines for each ancestor level, drawn in the gutter.
        let rect = response.response.rect;
        let stroke = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        for level in 0..depth {
            let x = rect.left() + level as f32 * INDENT + INDENT * 0.5;
            ui.painter()
                .line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
        }
        ui.add_space(10.0);
    }
}

impl eframe::App for ThreadApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let started = Instant::now();
        self.frames += 1;
        let ctx = ui.ctx().clone();

        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(6.0);
            let path = self.thread.group.split('.').collect::<Vec<_>>().join(" › ");
            ui.label(RichText::new(path).weak());
            ui.heading(&self.thread.subject);
            let visible = visible_count(&self.thread, &self.collapsed);
            ui.label(
                RichText::new(format!(
                    "{} posts, {} shown · ui {:.1} ms",
                    self.thread.posts.len(),
                    visible,
                    self.last_ui_time.as_secs_f64() * 1000.0
                ))
                .weak(),
            );
            ui.add_space(6.0);
        });

        let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(bench) = &self.bench {
            scroll_area = scroll_area.vertical_scroll_offset(bench.offset);
        } else if let Some(offset) = self.initial_scroll.take() {
            scroll_area = scroll_area.vertical_scroll_offset(offset);
        }

        let output = egui::CentralPanel::default()
            .show(ui, |ui| {
                scroll_area.show_viewport(ui, |ui, viewport| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    if self.naive {
                        let mut i = 0;
                        while i < self.thread.posts.len() {
                            self.post_ui(ui, i);
                            if self.collapsed.contains(&i) {
                                i += self.thread.posts[i].descendants;
                            }
                            i += 1;
                        }
                        return;
                    }
                    // Lay out only the posts near the viewport. Posts that have
                    // been laid out once remember their height; the rest use an
                    // estimate until they scroll into view.
                    const MARGIN: f32 = 300.0;
                    const ESTIMATE: f32 = 90.0;
                    let origin = ui.min_rect().top();
                    let mut gap = 0.0;
                    let mut i = 0;
                    while i < self.thread.posts.len() {
                        let known = self.heights[i];
                        let height = if known > 0.0 { known } else { ESTIMATE };
                        let y = ui.cursor().top() - origin + gap;
                        let near =
                            y + height >= viewport.min.y - MARGIN && y <= viewport.max.y + MARGIN;
                        if near {
                            if gap > 0.0 {
                                ui.add_space(gap);
                                gap = 0.0;
                            }
                            let start = ui.cursor().top();
                            self.post_ui(ui, i);
                            self.heights[i] = ui.cursor().top() - start;
                        } else {
                            gap += height;
                        }
                        if self.collapsed.contains(&i) {
                            i += self.thread.posts[i].descendants;
                        }
                        i += 1;
                    }
                    if gap > 0.0 {
                        ui.add_space(gap);
                    }
                })
            })
            .inner;

        self.last_ui_time = started.elapsed();

        // Benchmark: scroll a fixed distance per frame until the end.
        if let Some(bench) = &mut self.bench {
            let now = Instant::now();
            if let Some(last) = bench.last {
                bench.intervals.push(now - last);
                bench.ui_times.push(self.last_ui_time);
            }
            bench.last = Some(now);
            let max = (output.content_size.y - output.inner_rect.height()).max(0.0);
            if bench.offset >= max && bench.intervals.len() > 10 {
                report("egui", bench, output.content_size.y);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                // About 900 frames for the whole thread, at least 40 px per frame.
                bench.offset = (bench.offset + (max / 900.0).max(40.0)).min(max);
                ctx.request_repaint();
            }
        }

        // Screenshot: wait for images to load and layout to settle.
        if let Some(path) = self.screenshot.clone() {
            if self.frames == 30 {
                let done = self.screenshot_done.clone();
                let ctx2 = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image| {
                        save_png(&path, &image);
                        *done.lock().unwrap() = true;
                        ctx2.request_repaint();
                    }),
                ));
            }
            if *self.screenshot_done.lock().unwrap() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

fn visible_count(thread: &SampleThread, collapsed: &HashSet<usize>) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < thread.posts.len() {
        n += 1;
        if collapsed.contains(&i) {
            i += thread.posts[i].descendants;
        }
        i += 1;
    }
    n
}

fn save_png(path: &Path, image: &egui::ColorImage) {
    let (w, h) = (image.width(), image.height());
    let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
    let img = image::RgbaImage::from_raw(w as u32, h as u32, bytes).expect("image size");
    img.save(path).expect("save screenshot");
    println!("saved screenshot {} ({w}x{h})", path.display());
}

fn report(name: &str, bench: &Bench, content_height: f32) {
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
    let ui_avg = bench
        .ui_times
        .iter()
        .map(|d| d.as_secs_f64() * 1000.0)
        .sum::<f64>()
        / bench.ui_times.len() as f64;
    println!(
        "{name} bench: {} frames over {:.0}px in {:.1}s | frame interval avg {avg:.1} ms, p95 {p95:.1} ms, \
         max {:.1} ms, dropped (over 1.5x median): {slow} | ui() avg {ui_avg:.2} ms | rss {} MB",
        ms.len(),
        content_height,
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

fn main() -> eframe::Result {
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 820.0])
            .with_title("Kremvax spike (egui)"),
        ..Default::default()
    };
    eframe::run_native(
        "kremvax-spike-egui",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let collapsed = match args.collapse_depth {
                Some(d) => thread
                    .posts
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.depth == d && p.descendants > 0)
                    .map(|(i, _)| i)
                    .collect(),
                None => HashSet::new(),
            };
            let heights = vec![0.0; thread.posts.len()];
            Ok(Box::new(ThreadApp {
                heights,
                naive: args.naive,
                thread,
                collapsed,
                cache: CommonMarkCache::default(),
                frames: 0,
                initial_scroll: (args.scroll > 0.0).then_some(args.scroll),
                screenshot: args.screenshot,
                screenshot_done: Arc::new(Mutex::new(false)),
                bench: args.bench.then(|| Bench {
                    offset: 0.0,
                    last: None,
                    intervals: Vec::new(),
                    ui_times: Vec::new(),
                    started: Instant::now(),
                }),
                last_ui_time: Duration::ZERO,
            }))
        }),
    )
}
