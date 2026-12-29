# rsswind

Direct GPU-rendered CSS and Tailwind CSS v4 UI engine for Rust — zero WebView, zero HTML DOM, zero Node/JS runtime.

[![Crates.io](https://img.shields.io/crates/v/rsswind.svg)](https://crates.io/crates/rsswind)
[![Documentation](https://docs.rs/rsswind/badge.svg)](https://docs.rs/rsswind)
[![CI](https://github.com/AriajSarkar/rsswind/actions/workflows/ci.yml/badge.svg)](https://github.com/AriajSarkar/rsswind/actions)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](https://github.com/AriajSarkar/rsswind/blob/main/LICENSE-MIT)

![Coverage](https://raw.githubusercontent.com/AriajSarkar/rsswind/main/.github/assets/coverage.svg)

## Documentation

- **Site:** [ariajsarkar.github.io/rsswind](https://ariajsarkar.github.io/rsswind/) (deployed after each release)
- **LLM index:** [llms.txt](https://ariajsarkar.github.io/rsswind/llms.txt) · [llms-full.txt](https://ariajsarkar.github.io/rsswind/llms-full.txt)
- **Rustdoc:** [docs.rs/rsswind](https://docs.rs/rsswind)

## Install

```toml
[dependencies]
rsswind = "0.2.0"
```

With optional hardware GPU, window shell, compile-time class validation macros, or SVG/raster decoding:

```toml
[dependencies]
rsswind = { version = "0.2.0", features = ["shell", "macros", "media"] }
# Or use the standalone subcrates directly:
rsswind-macros = "0.2.0"
rsswind-media = "0.2.0"
```

## Feature Flags

| Feature | Default | Purpose |
| --- | --- | --- |
| `cpu` | Yes | Deterministic `vello_cpu` software renderer |
| `gpu` | No | `wgpu 30` + `vello_gpu` renderer & guarded `PipelineCache` |
| `shell` | No | Enables `gpu` + `winit`, `accesskit_winit`, `arboard`, `cursor-icon`, `notify` |
| `macros` | No | Zero-dependency compile-time `tw!` & `css_classes!` validators (`rsswind-macros`) |
| `media-svg` | No | Opt-in SVG rendering via `rsswind-media/svg` (`resvg`) |
| `media-raster` | No | Opt-in PNG/JPEG/WebP/GIF & `data:` URI decoding via `rsswind-media/raster` (`image`) |
| `media` | No | Enables `media-svg` + `media-raster` |
| `bundled-fonts` | No | Opt-in hook for applications embedding open-source fonts |

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
```

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). See [NOTICE](NOTICE).

Copyright (c) 2026 **AriajSarkar**.
