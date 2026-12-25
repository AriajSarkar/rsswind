#![deny(unsafe_code)]
//! M4 pilot: `winpop-updater`-class UI authored with pure-Rust Tailwind v4.3.5 + `ThemeSheet`.
//!
//! Run with `--headless-out <path.png>` to render deterministically via `vello_cpu`.

#[path = "pilot_common/mod.rs"]
mod pilot_common;

use rsswind::prelude::*;

const WIDTH: u32 = 880;
const HEIGHT: u32 = 620;

/// Equivalent to Vite's `src/index.css`, written purely in Rust.
fn app_styles() -> ThemeSheet {
    ThemeSheet::new()
        .color("surface", "oklch(0.18 0.015 260)")
        .color("panel", "oklch(0.23 0.018 260)")
        .color("accent", "oklch(0.64 0.21 255)")
        .color("ok", "oklch(0.72 0.16 155)")
        .color("warn", "oklch(0.78 0.14 80)")
        .color("ink", "oklch(0.95 0.01 255)")
        .color("muted", "oklch(0.74 0.02 255)")
        .utility(
            "card",
            "flex flex-col gap-2.5 p-3.5 rounded-xl bg-panel border border-slate-700",
        )
        .utility(
            "btn-primary",
            "px-5 py-2.5 rounded-full bg-accent text-white font-semibold hover:bg-blue-500 cursor-pointer",
        )
}

fn build_updater_tree() -> Node {
    let history = [
        ("Security", "kernel-headers 6.12.8", "Installed", true),
        ("Desktop", "shell-panel 2.4.1", "Installed", true),
        ("Drivers", "mesa-vulkan 25.0.2", "Pending", false),
        ("Runtime", "system-fonts 1.18.0", "Installed", true),
    ];
    let log_lines = [
        "[12:00:01] Checking release metadata channel=stable",
        "[12:00:02] Verified archive signature (ed25519)",
        "[12:00:04] Downloading mesa-vulkan 25.0.2 (68% complete)",
        "[12:00:05] Staging package payload cleanly",
        "[12:00:06] Ready to apply after verification",
    ];

    let history_rows = history.into_iter().map(|(cat, pkg, status, ok)| {
        let badge = if ok {
            "px-2 py-0.5 rounded-full bg-emerald-950 text-ok text-xs"
        } else {
            "px-2 py-0.5 rounded-full bg-amber-950 text-warn text-xs"
        };
        div("flex flex-row items-center justify-between px-2.5 py-2 rounded-lg bg-slate-900")
            .child(text(format!("{cat}  -  {pkg}"), "text-ink"))
            .child(div(badge).child(text(status, "")))
    });

    div("flex flex-col w-[880px] h-[620px] p-5 gap-3.5 bg-surface text-ink text-[13px]")
        .id("updater-root")
        .child(
            div("flex flex-row items-center justify-between p-5 rounded-2xl bg-linear-to-br from-blue-600/40 to-indigo-900/50 shadow-xl")
                .child(
                    div("flex flex-col gap-1.5")
                        .child(text("System Updates", "text-[22px] font-bold text-ink"))
                        .child(text("3 packages up to date, 1 update downloading", "text-muted")),
                )
                .child(button("Pause Update", "btn-primary").id("primary-action")),
        )
        .child(
            div("card")
                .child(text("Downloading mesa-vulkan 25.0.2 - 68%", "text-ink"))
                .child(
                    div("flex w-[808px] h-2.5 rounded-full bg-slate-950 overflow-hidden")
                        .child(div("w-[550px] h-2.5 rounded-full bg-ok")),
                ),
        )
        .child(
            div("card")
                .child(
                    div("flex flex-row items-center justify-between gap-3")
                        .child(text("Update History", "text-ink font-semibold"))
                        .child(
                            div("flex flex-row items-center justify-between w-[240px] px-3 py-2 rounded-lg bg-slate-800 border border-slate-600")
                                .role(Role::Menu)
                                .label("Filter updates")
                                .child(text("Category: All Updates", "text-ink")),
                        ),
                )
                .children(history_rows),
        )
        .child(
            div("card")
                .child(text("Activity Log (Resizable Read-Only)", "text-ink font-semibold"))
                .child(
                    scroll_view("flex flex-col h-[156px] px-3 py-2.5 gap-1 rounded-xl bg-slate-950 border border-slate-800 overflow-y-scroll scrollbar-thin text-xs text-slate-300")
                        .id("activity-log")
                        .role(Role::List)
                        .label("Activity log (read-only)")
                        .children(log_lines.into_iter().map(|line| text(line, ""))),
                ),
        )
}

fn main() -> Result<()> {
    let root = build_updater_tree();
    let sheet = app_styles().compile_for_tree(&root)?;
    let app = AppState::new(root, sheet.clone());
    let env = MediaEnv {
        viewport_width: 880.0,
        viewport_height: 620.0,
        prefers_dark: true,
        ..MediaEnv::default()
    };
    let frame = pilot_common::render_ui_frame(
        app.root(),
        &sheet,
        &env,
        WIDTH,
        HEIGHT,
        rsswind::Color::from_srgb_u8(16, 20, 30, 255),
    )?;
    if let Some(out) = pilot_common::parse_headless_out() {
        pilot_common::write_png_file(&out, &frame)?;
        println!(
            "updater_pilot: rendered {}x{} ({} bytes) -> {}",
            frame.width,
            frame.height,
            frame.rgba.len(),
            out.display()
        );
    } else {
        println!(
            "updater_pilot: built {}x{} frame ({} bytes); pass --headless-out <png> to save",
            frame.width,
            frame.height,
            frame.rgba.len()
        );
    }
    Ok(())
}
