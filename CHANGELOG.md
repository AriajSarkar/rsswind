# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-27

### Added
- Shared immutable IR (`src/ir/`), unified `RsswindError` / `Result<T>`, and modular engine architecture (`css`, `layout`, `paint`, `anim`, `gpu`, `ui`, `shell`, `dx`).
- **CSS (`src/css/`):** `cssparser 0.38` Tailwind CSS v4.0–v4.3.5 engine (`@import`, `@layer`, `@theme`, `@property`, `@keyframes`, `@starting-style`, `@media`/`@container` queries, `@custom-variant`, OKLCH/OKLAB/HWB/LAB/LCH/Display-P3/`color-mix()`/`light-dark()`, `calc()`/`clamp()`, logical properties, `:has()`, `::before`/`::after`/`::marker`, `group`/`peer`, and explicit diagnostics).
- **Layout (`src/layout/`):** `taffy 0.17` + `parley 0.14` bridges (CSS `subgrid`, intrinsic `min_size`/`max_size`, `last-baseline`, `display: contents`/`flow-root`, `text-wrap: balance`/`pretty`, `text-box-trim`, `text-indent`, `font-stretch`, `list-style-*`, `hyphens`, RTL/BiDi, fractional DPI, stacking contexts, and unified overlay scrollbars).
- **Paint (`src/paint/`):** `vello_cpu 0.5` + backend-agnostic `DisplayList`, W3C L2 blend modes, `oklch` gradients, `background-clip: text`, `background-{size,position,repeat,origin,attachment}`, elliptical inner border SDF + diagonal miter bevels, `ring`/`inset-ring`, `box-shadow`/`inset-shadow`, `text-shadow`, `drop-shadow`, separable Gaussian `backdrop-filter` (including `opacity()`), `mask-*` geometry/modes/composite, projective 3D transforms, and 3× FIR RGB subpixel masks.
- **Animation & GPU (`src/anim/`, `src/gpu/`):** `cubic-bezier`/`steps`, `@keyframes`, `@property` interpolation, `prefers-reduced-motion`, 0%-idle scheduler, Vulkan-first Linux/Windows + Metal macOS adapter selection (`LowPower` default), guarded `PipelineCache`, reusable `RenderTargetPool`, linear-light WGSL color-filter/blur/luminance-mask/blend/backdrop-replace passes, bounded 256-entry GPU LCD subpixel cache, and `vello_cpu` fallback.
- **UI, Shell & DX (`src/ui/`, `src/shell/`, `src/dx/`):** Fluent builder, `VirtualRows`/`VirtualHeights`, pointer/keyboard/IME editing with caret/selection/scroll/undo, native `checkbox`/`radio`/`progress` (`accent-color`/`appearance`/`forced-color-adjust`), `open:` popover/dialog dismissal + modal focus trap, interactive overlay scrollbars, `AccessKit`, `arboard`, `winit 0.30`, debounced `notify 9` CSS hot-reload, and box/cascade inspector.
- **Optional media subcrate (`crates/rsswind-media`):** Zero-cycle, zero-`unsafe` DoS-bounded SVG (`resvg 0.45.1`) and raster/data-URI (`image 0.25.10`) decoding behind `media-svg`, `media-raster`, and `media` features.
- **Verification & Tooling:** `crates/rsswind-testkit` (`publish = false`), `examples/{updater,taskmgr}_pilot.rs`, `benches/rsswind_bench.rs`, `coverage/manifest.json` + `.github/assets/coverage.svg` (`scripts/coverage_report.py`), `rustfmt.toml`, `deny.toml`, `NOTICE`, and GitHub Actions CI/release workflows.

## [0.0.1] - 2026-12-24

### Added
- Initial `rsswind` crate reservation (`MIT OR Apache-2.0`).
