//! Grid track/span and alignment conversion helpers for [`super::style_convert`].

use taffy::prelude::*;

use crate::ir::{AlignMode, GridAutoFlow as IrGridAutoFlow, GridSpan, GridTrack, JustifyMode};

pub(super) const fn map_align_items(mode: AlignMode) -> AlignItems {
    match mode {
        AlignMode::Stretch => AlignItems::STRETCH,
        AlignMode::Start => AlignItems::FLEX_START,
        AlignMode::Center => AlignItems::CENTER,
        AlignMode::End => AlignItems::FLEX_END,
        AlignMode::Baseline | AlignMode::LastBaseline => AlignItems::BASELINE,
    }
}

pub(super) const fn map_justify_content(mode: JustifyMode) -> JustifyContent {
    match mode {
        JustifyMode::Start => JustifyContent::FLEX_START,
        JustifyMode::Center => JustifyContent::CENTER,
        JustifyMode::End => JustifyContent::FLEX_END,
        JustifyMode::SpaceBetween => JustifyContent::SPACE_BETWEEN,
        JustifyMode::SpaceAround => JustifyContent::SPACE_AROUND,
        JustifyMode::SpaceEvenly => JustifyContent::SPACE_EVENLY,
    }
}

pub(super) const fn map_align_content(mode: JustifyMode) -> AlignContent {
    match mode {
        JustifyMode::Start => AlignContent::FLEX_START,
        JustifyMode::Center => AlignContent::CENTER,
        JustifyMode::End => AlignContent::FLEX_END,
        JustifyMode::SpaceBetween => AlignContent::SPACE_BETWEEN,
        JustifyMode::SpaceAround => AlignContent::SPACE_AROUND,
        JustifyMode::SpaceEvenly => AlignContent::SPACE_EVENLY,
    }
}

pub(super) fn resolve_grid_templates(
    style: &crate::ir::ComputedStyle,
    zoom: f32,
) -> (Vec<GridTemplateComponent<String>>, Vec<GridTemplateComponent<String>>) {
    if style.display != crate::ir::DisplayMode::Grid {
        return (Vec::new(), Vec::new());
    }
    let cols = if !style.grid_tracks_cols.is_empty() {
        convert_grid_tracks(&style.grid_tracks_cols, zoom)
    } else if style.grid_columns > 0 {
        evenly_sized_tracks(style.grid_columns)
    } else {
        Vec::new()
    };
    let rows = convert_grid_tracks(&style.grid_tracks_rows, zoom);
    (cols, rows)
}

pub(super) fn convert_grid_tracks(
    tracks: &[GridTrack],
    zoom: f32,
) -> Vec<GridTemplateComponent<String>> {
    tracks
        .iter()
        .map(|track| GridTemplateComponent::Single(convert_track_fn(track, zoom)))
        .collect()
}

fn convert_track_fn(track: &GridTrack, zoom: f32) -> TrackSizingFunction {
    match track {
        GridTrack::Px(v) => length((*v).max(0.0) * zoom),
        GridTrack::Pct(p) => percent(*p),
        GridTrack::Fr(f) => fr((*f).max(0.0)),
        GridTrack::Auto => auto(),
        GridTrack::MinContent => min_content(),
        GridTrack::MaxContent => max_content(),
        GridTrack::MinMax(lo, hi) => {
            minmax(convert_min_track(lo, zoom), convert_max_track(hi, zoom))
        }
    }
}

fn convert_min_track(track: &GridTrack, zoom: f32) -> MinTrackSizingFunction {
    match track {
        GridTrack::Px(v) => length((*v).max(0.0) * zoom),
        GridTrack::Pct(p) => percent(*p),
        GridTrack::MinContent => min_content(),
        GridTrack::MaxContent => max_content(),
        GridTrack::Auto | GridTrack::Fr(_) | GridTrack::MinMax(_, _) => auto(),
    }
}

fn convert_max_track(track: &GridTrack, zoom: f32) -> MaxTrackSizingFunction {
    match track {
        GridTrack::Px(v) => length((*v).max(0.0) * zoom),
        GridTrack::Pct(p) => percent(*p),
        GridTrack::Fr(f) => fr((*f).max(0.0)),
        GridTrack::MinContent => min_content(),
        GridTrack::MaxContent => max_content(),
        GridTrack::Auto | GridTrack::MinMax(_, _) => auto(),
    }
}

pub(super) const fn map_grid_auto_flow(flow: IrGridAutoFlow) -> GridAutoFlow {
    match flow {
        IrGridAutoFlow::Row => GridAutoFlow::Row,
        IrGridAutoFlow::Column => GridAutoFlow::Column,
        IrGridAutoFlow::RowDense => GridAutoFlow::RowDense,
        IrGridAutoFlow::ColumnDense => GridAutoFlow::ColumnDense,
    }
}

pub(super) fn convert_auto_tracks(tracks: &[GridTrack], zoom: f32) -> Vec<TrackSizingFunction> {
    tracks.iter().map(|track| convert_track_fn(track, zoom)).collect()
}

pub(super) fn convert_grid_span(placement: GridSpan) -> Line<GridPlacement> {
    let start = placement.start.filter(|&s| s != 0).map_or(GridPlacement::Auto, line);
    let end = if let Some(end_line) = placement.end.filter(|&e| e != 0) {
        line(end_line)
    } else {
        placement.span.filter(|&s| s > 0).map_or(GridPlacement::Auto, span)
    };
    Line {
        start,
        end,
    }
}

pub(super) fn edges_lp(e: crate::ir::EdgeSizes, z: f32) -> Rect<LengthPercentage> {
    Rect {
        top: length(e.top * z),
        right: length(e.right * z),
        bottom: length(e.bottom * z),
        left: length(e.left * z),
    }
}

pub(super) fn edges_lpa(
    e: crate::ir::EdgeSizes,
    is_auto: [bool; 4],
    z: f32,
) -> Rect<LengthPercentageAuto> {
    let pick = |flag: bool, val: f32| {
        if flag {
            auto()
        } else {
            length(val * z)
        }
    };
    Rect {
        top: pick(is_auto[0], e.top),
        right: pick(is_auto[1], e.right),
        bottom: pick(is_auto[2], e.bottom),
        left: pick(is_auto[3], e.left),
    }
}

pub(super) fn border_lp(b: &crate::ir::Borders, z: f32) -> Rect<LengthPercentage> {
    let side = |s: &crate::ir::BorderSide| {
        if s.style == crate::ir::LineStyle::None {
            length(0.0)
        } else {
            length(s.width.max(0.0) * z)
        }
    };
    Rect {
        top: side(&b.top),
        right: side(&b.right),
        bottom: side(&b.bottom),
        left: side(&b.left),
    }
}
