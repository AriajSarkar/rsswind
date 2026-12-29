# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-29

### Added
- **Zero-dep `crates/rsswind-macros` (`macros` feature):** compile-time `tw!` and `css_classes!` Tailwind CSS v4 grammar/variant validators with empty `[dependencies]`.
- **Bounded Caches, Interning & Delta Engine:** shared default theme token `Arc` + direct palette lookup, scoped `CssInterner` (`16,384` atoms / `512 KiB`), incremental `expand_class_delta` + `RuleIndex::append_rules`, deduplicated `StyleCache` (`2,048` / `4 MiB`), LRU-25% `InlineDeclCache` (`512` / `256 KiB`), and `ThemeSheet::{safelist, source_dir, override_tokens, apply_token_overrides}`.
- **Shared Text Shaping & CPU Engine:** unified `SharedTextCache` (`4 MiB` / `2,048` entries, `font_epoch`, `text_indent`, `last_baseline`, `from-font` metrics, 16-entry active `parley::Layout` LRU), persistent `CpuRasterizer` with tight-bbox offscreen layers, `paint::compute_skip_ink_segments`, `paint::fill_rounded_rect_blended`, and `O(N)` background-image merging.
- **GPU Scratch Budgets & Parity:** tight-bbox bucketed scratch textures with idle-frame eviction, collision-safe `SubpixelCacheKey` (`4 MiB` cap), `4 MiB` text cache, `image_cache` ceiling, `vello_gpu` atlas/layer caps, `wgpu` slab hints (`4..16 MiB`), `PipelineCache` wired into all 6 custom WGSL passes, GPU `MaskGeomPass` (`mask_{size,position,repeat,mode,composite}`), inverse-homography projective 3D warp pass, `BackgroundImage`/`FillGradient` blend routing (incl. `PlusLighter`/`PlusDarker`), `BgRepeat::{Space, Round}`, `BgAttachment::Fixed`, elliptical inner border cutouts, and GPU `skip-ink` text decorations.
- **Desktop Primitives & Multi-Window Shell:** `ContextMenuState`, `TooltipState` + `Node::tooltip`, `ToastQueue` + AccessKit live announcements, internal/file drag-and-drop, keyboard-navigable `DataGridState`, exact `measure_wrapped_height` `textarea` scrolling, IME preedit underline + dynamic `set_ime_allowed`, persistent rich `ClipboardHandle` (text/HTML/RGBA), multi-window `ShellHost`, and OS `ThemeChanged` sync.
- **Typed Helpers, Benchmarks & Cross-Platform CI:** `TwPalette` and `cx` in `src/tw.rs`, 10k-row `criterion` benchmarks, 1,000-frame CPU/GPU `Pss` drift tests, non-Linux `pci_power.rs` `cfg` fix, and GitHub Actions `ubuntu-latest` / `windows-latest` / `macos-latest` CI matrix.
- **Dynamic Docs & Release Pages Pipeline:** monochrome Primer/Slate + chrome-only Liquid Glass documentation site (`docs/`), `llms.txt` / `llms-full.txt`, zero-dependency stdlib `scripts/{build_docs,docs_rustdoc}.py` emitting live `meta.json` / `coverage.json` / `api-index.json` + workspace rustdoc, and reusable `.github/workflows/pages.yml` deployed automatically after release tag pushes.

### Changed
- Canonical test-verified coverage updated to `88/94` (`94%`), `82/88` features (`221` verified test checks), `6` partial, `0` missing, `6/6` milestones, `7` excluded.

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
