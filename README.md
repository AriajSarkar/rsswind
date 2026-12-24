# rsswind

Direct GPU-rendered CSS and Tailwind CSS v4 UI engine for Rust — built for consistent cross-platform desktop interfaces without platform WebViews.

## Status

`0.0.1` — **Initial name reservation (pre-release).** No runtime APIs are implemented yet.

## Planned Goals

- Full Tailwind CSS v4 utility, variant, `@theme`, `@layer`, `@property`, `color-mix()`, and `oklch()` visual parity rendered directly on the GPU (`wgpu` — Vulkan on Linux/Windows, Metal on macOS).
- Zero WebKit / WebView runtime bloat across Linux, Windows, and macOS.
- Linear-light gamma-correct text blending, stem darkening, modern shadows (`box-shadow`, `text-shadow`, colored `drop-shadow`), `backdrop-filter`, masking, and native scrollbar styling.
- Headless visual-regression testing against reference Tailwind v4 output.

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

Copyright (c) 2026 **AriajSarkar**.
