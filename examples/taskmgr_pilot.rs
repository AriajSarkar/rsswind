#![deny(unsafe_code)]
//! M5 pilot: `winpop-taskmgr`-class UI authored with pure-Rust Tailwind v4.3.5 + `ThemeSheet`.

#[path = "pilot_common/mod.rs"]
mod pilot_common;

use rsswind::ir::{Color, ComputedStyle, CornerRadii, PositionMode};
use rsswind::prelude::*;

const WIDTH: u32 = 1040;
const HEIGHT: u32 = 660;
const PROCESS_COUNT: usize = 1_000;
const ROW_HEIGHT: f32 = 28.0;
const VIEWPORT_ROWS_H: f32 = 340.0;

const TABS: [&str; 8] = [
    "Processes",
    "Performance",
    "App history",
    "Startup apps",
    "Users",
    "Details",
    "Services",
    "Settings",
];

fn taskmgr_styles(dark: bool) -> ThemeSheet {
    let (bg, sidebar, panel, row_alt, ink, muted, border) = if dark {
        (
            "oklch(0.16 0.012 260)",
            "oklch(0.19 0.014 260)",
            "oklch(0.22 0.016 260)",
            "oklch(0.20 0.012 260)",
            "oklch(0.95 0.01 255)",
            "oklch(0.70 0.02 255)",
            "oklch(0.32 0.02 260)",
        )
    } else {
        (
            "oklch(0.97 0.005 255)",
            "oklch(0.94 0.006 255)",
            "oklch(0.99 0.002 255)",
            "oklch(0.95 0.005 255)",
            "oklch(0.18 0.015 260)",
            "oklch(0.45 0.02 260)",
            "oklch(0.84 0.015 255)",
        )
    };
    ThemeSheet::new()
        .color("bg", bg)
        .color("sidebar", sidebar)
        .color("panel", panel)
        .color("row-alt", row_alt)
        .color("ink", ink)
        .color("muted", muted)
        .color("border", border)
        .color("cpu", "oklch(0.66 0.19 250)")
        .color("mem", "oklch(0.66 0.18 300)")
        .utility(
            "spark-card",
            "flex flex-col flex-1 p-3 gap-2 rounded-xl bg-panel border border-border",
        )
        .utility("proc-row", "flex flex-row items-center justify-between h-7 px-3 tabular-nums")
}

fn spark_box(title: &str, bar_cls: &str, samples: &[f32]) -> Node {
    let bars = samples.iter().map(|&h| {
        let style = ComputedStyle {
            height: Some(h.clamp(6.0, 68.0)),
            ..ComputedStyle::default()
        };
        div(bar_cls).style(style)
    });
    div("spark-card").child(text(title, "text-ink font-semibold")).child(
        div("flex flex-row items-end gap-[3px] h-[76px] p-1 rounded-md bg-bg").children(bars),
    )
}

fn build_taskmgr_tree(dark: bool) -> (Node, usize) {
    let tabs = TABS.iter().enumerate().map(|(idx, name)| {
        let cls = if idx == 0 {
            "px-2.5 py-2 rounded-md bg-blue-900 text-white font-semibold"
        } else {
            "px-2.5 py-2 rounded-md text-muted"
        };
        div(cls).role(Role::Tab).child(text(*name, ""))
    });

    let cpu_samples = [
        18.0, 26.0, 22.0, 34.0, 48.0, 40.0, 56.0, 62.0, 52.0, 46.0, 58.0, 64.0, 44.0, 38.0, 42.0,
        50.0, 36.0, 40.0, 32.0, 28.0,
    ];
    let mem_samples = [
        44.0, 44.0, 45.0, 47.0, 46.0, 48.0, 50.0, 49.0, 51.0, 51.0, 52.0, 52.0, 53.0, 52.0, 51.0,
        50.0, 50.0, 51.0, 52.0, 52.0,
    ];

    let spec = VirtualRows::new(PROCESS_COUNT, ROW_HEIGHT, VIEWPORT_ROWS_H)
        .overscan(1)
        .scroll_offset(0.0);
    let rows = virtual_slice(spec, |idx, _y| {
        let cls = if idx % 2 == 0 {
            "proc-row"
        } else {
            "proc-row bg-row-alt"
        };
        #[allow(clippy::cast_precision_loss)]
        let cpu = ((idx * 7) % 100) as f32 * 0.42;
        #[allow(clippy::cast_precision_loss)]
        let mem = 18.0 + ((idx * 13) % 240) as f32;
        div(cls)
            .role(Role::Row)
            .child(text(format!("worker-{idx:04}"), "text-ink"))
            .child(text(format!("{cpu:4.1}%"), "text-muted"))
            .child(text(format!("{mem:5.1} MB"), "text-muted"))
    });
    let materialized = rows.len();

    let ctx_style = ComputedStyle {
        position: PositionMode::Absolute,
        inset: [Some(270.0), None, None, Some(780.0)],
        z_index: Some(20),
        radii: CornerRadii::all(8.0),
        ..ComputedStyle::default()
    };
    let toggle_label = if dark {
        "Theme: Dark"
    } else {
        "Theme: Light"
    };

    let root = div("flex flex-row w-[1040px] h-[660px] bg-bg text-ink text-xs")
        .id("taskmgr-root")
        .child(
            div("flex flex-col w-[180px] px-2.5 py-3.5 gap-1.5 bg-sidebar border-r border-border")
                .role(Role::TabList)
                .child(text("Task Manager", "font-bold text-sm text-ink"))
                .children(tabs),
        )
        .child(
            div("flex flex-col flex-1 p-4 gap-3")
                .child(
                    div("flex flex-row items-center justify-between")
                        .child(text("Processes", "text-[18px] font-bold text-ink"))
                        .child(button(
                            toggle_label,
                            "px-3 py-1.5 rounded-md bg-panel border border-border text-ink cursor-pointer",
                        )),
                )
                .child(
                    div("flex flex-row gap-3")
                        .child(spark_box("CPU", "w-3 rounded-[2px] bg-cpu", &cpu_samples))
                        .child(spark_box("Memory", "w-3 rounded-[2px] bg-mem", &mem_samples)),
                )
                .child(
                    scroll_view("flex flex-col h-[340px] rounded-xl bg-panel border border-border overflow-y-scroll scrollbar-thin")
                        .id("process-table")
                        .role(Role::Table)
                        .virtual_rows(spec)
                        .children(rows),
                ),
        )
        .child(
            div("flex flex-col w-[170px] p-1.5 gap-1 rounded-lg bg-panel border border-border shadow-xl")
                .role(Role::Menu)
                .style(ctx_style)
                .child(div("px-2 py-1.5 rounded-sm text-ink").child(text("End task", "")))
                .child(div("px-2 py-1.5 rounded-sm text-ink").child(text("Efficiency mode", "")))
                .child(div("px-2 py-1.5 rounded-sm text-ink").child(text("Properties", ""))),
        );
    (root, materialized)
}

fn main() -> Result<()> {
    let (dark_root, visible_rows) = build_taskmgr_tree(true);
    let dark_sheet = taskmgr_styles(true).compile_for_tree(&dark_root)?;
    let env_dark = MediaEnv {
        viewport_width: 1040.0,
        viewport_height: 660.0,
        prefers_dark: true,
        ..MediaEnv::default()
    };
    let dark_frame = pilot_common::render_ui_frame(
        &dark_root,
        &dark_sheet,
        &env_dark,
        WIDTH,
        HEIGHT,
        Color::from_srgb_u8(16, 18, 24, 255),
    )?;

    let (light_root, _) = build_taskmgr_tree(false);
    let light_sheet = taskmgr_styles(false).compile_for_tree(&light_root)?;
    let env_light = MediaEnv {
        viewport_width: 1040.0,
        viewport_height: 660.0,
        prefers_dark: false,
        ..MediaEnv::default()
    };
    let light_frame = pilot_common::render_ui_frame(
        &light_root,
        &light_sheet,
        &env_light,
        WIDTH,
        HEIGHT,
        Color::from_srgb_u8(245, 247, 250, 255),
    )?;
    let light_diff = dark_frame.rgba != light_frame.rgba;

    if let Some(out) = pilot_common::parse_headless_out() {
        pilot_common::write_png_file(&out, &dark_frame)?;
        println!(
            "taskmgr_pilot: rendered {}x{} ({} visible/{} total rows, light_diff={}) -> {}",
            dark_frame.width,
            dark_frame.height,
            visible_rows,
            PROCESS_COUNT,
            light_diff,
            out.display()
        );
    } else {
        println!(
            "taskmgr_pilot: built {}x{} frame ({} visible/{} total rows, light_diff={})",
            dark_frame.width, dark_frame.height, visible_rows, PROCESS_COUNT, light_diff
        );
    }
    Ok(())
}
