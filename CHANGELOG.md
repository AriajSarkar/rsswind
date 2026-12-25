# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Shared immutable IR (`src/ir/`), unified `RsswindError` / `Result<T>`, and modular M1–M5 architecture (`css`, `layout`, `paint`, `anim`, `gpu`, `ui`, `shell`, `dx`).
- **CSS (`src/css/`):** `cssparser 0.38` Tailwind CSS v4.0–v4.3.5 engine (`@layer`, `@theme`, `@property`, `@keyframes`, `@starting-style`, `@media`/`@container` height queries, `@custom-variant`, OKLCH/OKLAB/Display-P3/`color-mix()`, `mauve`/`olive`/`mist`/`taupe` palettes, `calc()`/`clamp()`, logical properties, `hover:focus:`, `group`/`peer`, explicit unsupported diagnostics).
- **Layout (`src/layout/`):** `taffy 0.17` + `parley 0.14` bridge (CSS half-leading, `tab-size`, `font-feature-settings`, RTL/BiDi, fractional DPI, cached text measurement), Flex/Grid/Block, `zoom`, `sticky`/`fixed`, `scrollbar-gutter: stable`, CSS stacking contexts, and incremental dirty-subtree relayout.
- **Paint (`src/paint/`):** `vello_cpu 0.5` + backend-agnostic `DisplayList`, `oklch`/hue-arc gradients, analytical `erf` outer & `inset` `box-shadow`, `text-shadow-*`, colored `drop-shadow-*`, mixed borders + `outline` + `ring`, separable Gaussian `backdrop-filter: blur()`, `mask-*`, linear-light gamma blending + stem darkening, and overlay scrollbars.
- **Animation & GPU (`src/anim/`, `src/gpu/`):** `cubic-bezier`/`steps`, `@keyframes`, `@property` interpolation, `prefers-reduced-motion`, 0%-idle scheduler, Vulkan-first Linux/Windows + Metal macOS adapter selection, guarded `PipelineCache` (`Features::PIPELINE_CACHE`), and `vello_gpu 0.5` renderer with `vello_cpu` fallback.
- **UI, Shell & DX (`src/ui/`, `src/shell/`, `src/dx/`):** Fluent builder (`div().class(...)`), `VirtualRows` slicing, hit-testing, `:hover`/`:active`/`:focus-visible`, `AccessKit`, `arboard`, `winit 0.30` host, debounced `notify 9` CSS hot-reload, and box/cascade inspector.
- **Pilots, Benchmarks & Testkit:** `examples/{updater,taskmgr}_pilot.rs` (headless PNG rendering), `benches/rsswind_bench.rs`, and 8 conformance/visual/contract suites in `crates/rsswind-testkit` (`publish = false`, MIT `image-compare`).
- Repository tooling: `rustfmt.toml`, `deny.toml` (cargo-deny v2), `NOTICE`, and GitHub Actions CI/release workflows.

## [0.0.1] - 2026-12-24

### Added
- Initial `rsswind` crate reservation (`MIT OR Apache-2.0`).
