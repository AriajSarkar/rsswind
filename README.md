# rsswind

Pure-Rust GPU-rendered CSS and Tailwind CSS v4 UI engine for cross-platform desktop apps — zero WebView, zero Node/JS runtime shipped in your binary.

## Highlights

- **Low-power GPU-first rendering (`wgpu 30` + `vello_gpu 0.5`):** Vulkan-first on Linux/Windows, native Metal on macOS, DX12 fallback on Windows, guarded `wgpu::PipelineCache`, and deterministic `vello_cpu 0.5` fallback. Defaults to `GpuPowerPreference::LowPower` (picks integrated hardware GPU on hybrid laptops, discrete GPU on single-GPU desktops) without waking suspended dGPUs.
- **Real Tailwind CSS v4 & CSS engine (`src/css/`):** Built on `cssparser 0.38` + `color 0.3` — parses real stylesheets verbatim (`@import`, `@layer`, `@theme`, `@property`, `@keyframes`, `@starting-style`, `@media`, `@container`, `:where`/`:is`/`:not`, `var()`/`calc()`, `oklch`/`oklab`/`display-p3`/`color-mix()`), plus Tailwind v4 utilities (`bg-(--var)`, fractional spacing, `truncate`, `hover:*`/`active:*`/`disabled:*`, `group-*`/`peer-*`, `@lg:*` container variants).
- **Layout, Text & Effects (`src/layout/`, `src/paint/`):** `taffy 0.17` + `parley 0.14` (fractional HiDPI `0.5x–4.0x`, `white-space: nowrap`, `text-overflow: ellipsis`, `text-align`, vertical centering, runtime TTF/OTF icon font loading), RGBA image blitting (`object-fit`), nested stacking-context layers, 2D affine transforms, shadows, borders, outlines, gradients, masks, and overlay scrollbars.
- **Interactive Runtime & Shell (`src/ui/`, `src/shell/`, `src/dx/`):** Event bubbling, `on_click`/`on_double_click`/`on_right_click`/`on_scroll`/`on_input`/`on_change`/`on_key`, text editing with caret/selection/IME preedit & commit/clipboard, `VirtualRows`, `WindowAction` frameless titlebars, `winit 0.30.13`, `accesskit_winit 0.34.3`, `arboard 3.7`, debounced `notify 9` CSS hot-reload, and box/cascade inspector.

## Quick Start

Plug real CSS directly into `parse_stylesheet` and drive any Rust UI tree (standalone shell or custom framework adapter):

```rust
use rsswind::css::{MediaEnv, parse_stylesheet};
use rsswind::ir::Color;
use rsswind::tw::{button, div, span};
use rsswind::ui::AppState;

let css = r#"
@theme { --color-accent: oklch(0.64 0.21 255); }
[data-theme="dark"] { --bg: #111827; --fg: #f8fafc; }
"#;

let sheet = parse_stylesheet(css)?;
let root = div("flex flex-col gap-3 p-4 bg-(--bg) text-(--fg)")
    .attr("data-theme", "dark")
    .child(span("System Monitor", "text-sm font-semibold"))
    .child(button("Refresh", "px-3 py-1 rounded bg-(--color-accent) text-white"));

let mut app = AppState::new(root, sheet);
app.set_media_env(MediaEnv::default());
let _frame = app.render_cpu(800, 600, 1.0, Color::BLACK)?;
```

For windowed hardware-GPU apps under feature `shell`:

```rust
use rsswind::gpu::GpuBackendPreference;
use rsswind::ir::Color;
use rsswind::shell::{ShellPresenter, WindowConfig, run_shell};

let config = WindowConfig { title: "App".into(), decorations: false, ..WindowConfig::default() };
let presenter = ShellPresenter::new(GpuBackendPreference::from_env(), Color::BLACK);
run_shell(config, app, presenter)?;
```

To integrate with reactive Rust frameworks (Yew, Dioxus, Leptos, or custom state stores), map your component tree to `rsswind::ui::Node`, wire callbacks to send messages into your state store, and pass the updated tree to `app.set_root(...)` (which preserves IDs by `.id(...)`, focus, scroll offsets, and text-input caret/selection).

## GPU Selection (`RSSWIND_GPU`)

Override the default `LowPower` GPU policy at runtime via `RSSWIND_GPU`:

| Value | Behavior |
| --- | --- |
| *(unset)* / `low` / `integrated` | Prefer integrated hardware GPU (`LowPower`); uses discrete if it is the only hardware GPU |
| `high` / `discrete` | Prefer discrete hardware GPU (`HighPerformance`) |
| `auto` | Check PCI `runtime_status` on Linux without waking suspended dGPUs; pick discrete only if already active |
| `software` / `cpu` | Force `vello_cpu` software fallback |

## Feature Flags

| Feature | Default | Purpose |
| --- | --- | --- |
| `cpu` | Yes | Deterministic `vello_cpu` software renderer |
| `gpu` | No | `wgpu 30` + `vello_gpu` renderer & guarded `PipelineCache` |
| `shell` | No | Enables `gpu` + `winit`, `accesskit_winit`, `arboard`, `cursor-icon`, `notify` |
| `bundled-fonts` | No | Opt-in hook for applications embedding open-source fonts (no font blobs bundled) |

## Workspace Layout

- `.` (`rsswind`) — core engine (`ir`, `css`, `layout`, `paint`, `anim`, `gpu`, `ui`, `shell`, `dx`, `tw`, `error`).
- `crates/rsswind-testkit` (`publish = false`) — SSIM harness and conformance/visual/contract test suites.
- `examples/` — `updater_pilot` and `taskmgr_pilot`.
- `benches/` — `rsswind_bench` (`criterion`).

## Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo test --no-default-features --features cpu --lib
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
```

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). See [NOTICE](NOTICE).

Copyright (c) 2026 **AriajSarkar**.
