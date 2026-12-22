# Phase 0: GUI framework spike

Date: 2026-12-13

## Question

Which Rust GUI framework should the Kremvax flagship client use: GPUI Kit
(built on GPUI, the framework behind the Zed editor) or egui?

## What was built

The same screen in both frameworks, from the same data:

- `spikes/sample-thread`: a thread of 300 replies (configurable) built from
  real signed Kremvax events with `kremvax-core`, nested up to ten levels,
  with Markdown bodies: emphasis, quotes, lists, code blocks, links, an
  inline image, and a subject that changes partway through.
- `spikes/gui-egui`: the thread rendered with egui 0.38 and
  `egui_commonmark`.
- `spikes/gui-gpui`: the thread rendered with GPUI Kit 0.13 (upstream
  GPUI) and its `TextView` Markdown component.
- `spikes/capture-x11.py`: captures one window to a PNG, because GPUI can't
  capture its own window on Linux.

Both screens show the group path, the subject and post counts, then the
whole thread as an indented tree: guide lines for each level, a collapse
toggle with a hidden-reply count, a colored avatar, author, age, a changed
subject in italics, and the rendered Markdown body.

Both programs accept `--replies N`, `--scroll PX`, `--collapse-depth D` and
`--bench`. The benchmark scrolls through the whole thread in about 900
frames and reports frame timings.

```sh
cargo run --release -p gui-egui -- --bench
cargo +1.100.1 run --release -p gui-gpui -- --bench
```

## Results

### Rendering

Screenshots were taken at 2× scale. egui captured its own window; GPUI Kit
was captured through XWayland with `spikes/capture-x11.py`.

Both rendered the whole screen correctly, checked in screenshots: nesting
ten levels deep with guide lines, collapsed branches ("▸ 30", "51 shown"),
changed subjects, and Markdown italics, links, inline code, quotes (a bar
and muted text), bullet lists, code blocks and the inline image. egui adds a
copy button to code blocks; GPUI Kit labels them with their language.

Differences seen:

- **Text.** GPUI Kit's text looks more refined: larger default size, more
  generous line height, comfortable paragraph spacing. egui's text is clean
  but tighter, and the default theme looks like a developer tool.
- **Bold.** Neither showed true bold. egui shows `**strong**` as brighter
  text. GPUI Kit showed no difference at all for `**strong**` or for author
  names set to bold, while italics worked. GPUI Kit's default font is a
  virtual `.SystemUIFont` that GPUI maps to an installed family; on this
  system that mapping lost bold, even though Ubuntu Bold is installed.
  Bundling a known font with the app is the likely fix (not verified).
- **Text selection.** GPUI Kit's Markdown view can select text across a
  whole post (`selectable(true)`); egui selects within a single label. Not
  tested by hand.

### Scrolling

Release builds, scrolling the whole thread programmatically. The display
runs at 3840×2160 and about 30 Hz, so a frame every ~33.5 ms means the app
is keeping up. "Slow frames" are frames that took over 1.5× the median.

| Replies | egui: slow frames | egui: layout per frame | egui: memory | GPUI Kit: slow frames | GPUI Kit: memory |
|---|---|---|---|---|---|
| 300 | 9 of 916 | 1.5 ms | 264 MB | 6 of 1,106 | 173 MB |
| 2,000 | 13 of 1,049 | 1.7 ms | 266 MB | 6 of 1,114 | 177 MB |
| 10,000 | 16 of 1,050 | 2.1 ms | 308 MB | 12 of 2,558 | 218 MB |

GPUI doesn't expose a layout-time number comparable to egui's, so only
frame pacing and memory are compared. At 10,000 replies GPUI scrolled
600 px per frame and egui about 1,370 px (see the GPUI quirks below).

### Build and dependencies

| | egui | GPUI Kit |
|---|---|---|
| Rust version | 1.95 or newer (works on 1.98) | 1.100 (needs `trim_prefix_suffix` and `drop_guard`, stabilized after 1.98) |
| Extra system packages | none | `libxkbcommon-x11-dev` to link |
| Release build from scratch | about 2 min | about 3.5 min |
| Release binary | 31 MB | 54 MB |
| Crates in the dependency tree | about 410 | about 700 |
| Spike code | 380 lines, including 40 lines of hand-written virtualization | 335 lines |
| Capture its own window on Linux | yes (`ViewportCommand::Screenshot`) | no (`render_to_image` is macOS only) |

### Quirks found

**egui**

- No virtual list for rows of different heights. Drawing all 300 posts
  every frame took 14 ms per frame and couldn't finish the 2,000-reply
  benchmark in 5 minutes. Remembering each post's height and laying out only
  the posts near the viewport (about 40 lines) brought it to 1.5–2 ms.
- egui redoes layout every frame, so anything expensive must be cached by
  hand.

**GPUI Kit**

- Its `list` treats rows it hasn't laid out yet as zero height. The first
  programmatic `scroll_by(41px)` jumped from post 0 to post 293.
  `reset_with_uniform_height` fixes this by giving unmeasured rows an
  estimate.
- Even with the estimate, a single programmatic scroll larger than about a
  screen (1,200 px or more at 10,000 replies) jumped to the end; 900 px and
  less worked. Mouse-wheel scrolling uses small steps, but "jump ahead"
  features need GPUI's scroll-to-item calls instead.
- Collapsing and expanding with `ListState::splice` keeps the measured
  heights of the rows that stay.

## Assessment

**GPUI Kit** gives the better reading experience out of the box: more
refined text, a real virtual list for rows of different heights, less
memory, Markdown with selectable text, polished themes, and (per its
documentation) accessibility, headless UI tests and WebAssembly. Its costs
are a very new Rust toolchain, an extra system package, a larger build and
binary, a young API (0.13) that will change, the quirks above, and no
self-capture for automated screenshot tests on Linux.

**egui** is mature, quick to build, and runs on the toolchain already
installed. Two Nostr desktop clients (Notedeck and Gossip) use it. Its
costs are the developer-tool look, tighter text, and virtualization and
caching that we write and maintain ourselves.

## Decision

GPUI Kit, decided 2026-12-13.

## Recommendation

GPUI Kit, because Kremvax is a reading-heavy app and its flagship client
should look and feel polished. To manage the risk:

- Pin Rust 1.100 with a `rust-toolchain.toml`.
- Keep all logic in `kremvax-core`, so the GUI only draws state and sends
  commands. Switching to egui later would then mean rewriting only the
  views.
- Fix bold text early in Phase 2 by bundling a font.

## Reproducing

```sh
# egui
cd spikes/gui-egui
cargo run --release -- --bench
cargo run --release -- --screenshot egui.png
cd ../..

# GPUI Kit (needs libxkbcommon-x11-dev)
cargo run --release -p gui-gpui -- --bench
env -u WAYLAND_DISPLAY GPUI_X11_SCALE_FACTOR=2 cargo run -p gui-gpui &
python3 spikes/capture-x11.py "Kremvax spike (GPUI" gpui.png
```

The repo now pins Rust 1.100.1 in `rust-toolchain.toml`. `gui-gpui` is
left out of the workspace's default members because it needs
`libxkbcommon-x11-dev` to link, so plain `cargo build` and `cargo test`
work without it.

Since 2026-12-22, `gui-egui` is a Cargo workspace of its own, because egui
and GPUI Kit 1.1 can't share a lock file, and `gui-gpui` builds with GPUI
Kit 1.1. The results above are for the versions named there.
