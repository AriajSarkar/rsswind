#!/usr/bin/env python3
"""Validate rsswind coverage/manifest.json against real cargo test output and render .github/assets/coverage.svg."""

from __future__ import annotations

import argparse
import html
import json
import math
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any

ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
RUNNING_RE = re.compile(r"^\s*Running\s+([^\s]+)(?:\s+([^\s]+))?\s+\((.+)\)\s*$")
DOCTEST_RE = re.compile(r"^\s*Doc-tests\s+([^\s]+)\s*$")
TEST_LINE_RE = re.compile(r"^test\s+(.+?)\s+\.\.\.\s+(ok|FAILED|ignored)(?:\s*,.*)?$")
LIST_LINE_RE = re.compile(r"^(.+?):\s+test\s*$")
SUMMARY_RE = re.compile(
    r"^test result:\s+(ok|FAILED)\.\s+"
    r"(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;\s+"
    r"(\d+)\s+measured;\s+(\d+)\s+filtered out"
)
TERSE_RE = re.compile(r"^[.iF]+$")
BIN_HASH_RE = re.compile(r"([^/\\]+)-[0-9a-f]{8,}$")


@dataclass(frozen=True)
class TargetRun:
    target: str
    results: dict[str, str]
    passed: int
    failed: int
    ignored: int
    filtered_out: int
    saw_terse: bool
    summary_status: str | None


@dataclass(frozen=True)
class AreaStats:
    area_id: str
    name: str
    kind: str
    verified: int
    partial: int
    missing: int
    total: int

    @property
    def ratio(self) -> float:
        return (self.verified / self.total) if self.total else 0.0


def strip_ansi(text: str) -> str:
    return ANSI_RE.sub("", text)


def normalize_target(kind_or_path: str, maybe_path: str | None, binary_path: str) -> str:
    if kind_or_path == "unittests":
        match = BIN_HASH_RE.search(binary_path)
        return match.group(1) if match else (maybe_path or binary_path)
    if maybe_path and maybe_path.startswith("tests/"):
        return Path(maybe_path).stem
    if kind_or_path.startswith("tests/"):
        return Path(kind_or_path).stem
    match = BIN_HASH_RE.search(binary_path)
    return match.group(1) if match else Path(kind_or_path).stem


def parse_list_output(text: str) -> dict[str, list[str]]:
    targets: dict[str, list[str]] = {}
    current: str | None = None
    for raw_line in strip_ansi(text).splitlines():
        line = raw_line.strip()
        m_doc = DOCTEST_RE.match(line)
        if m_doc:
            current = f"doctest:{m_doc.group(1)}"
            targets.setdefault(current, [])
            continue
        m_run = RUNNING_RE.match(line)
        if m_run:
            current = normalize_target(m_run.group(1), m_run.group(2), m_run.group(3))
            targets.setdefault(current, [])
            continue
        m_list = LIST_LINE_RE.match(line)
        if m_list and current is not None:
            targets[current].append(m_list.group(1).strip())
    return targets


def parse_test_output(
    text: str, list_targets: dict[str, list[str]] | None = None
) -> tuple[dict[str, TargetRun], list[str]]:
    errors: list[str] = []
    runs: dict[str, TargetRun] = {}
    current: str | None = None
    cur_results: dict[str, str] = {}
    cur_terse = False
    cur_passed = cur_failed = cur_ignored = cur_filtered = 0
    cur_status: str | None = None

    def flush() -> None:
        nonlocal current, cur_results, cur_terse, cur_passed, cur_failed, cur_ignored
        nonlocal cur_filtered, cur_status
        if current is None:
            return
        if cur_terse and not cur_results and (cur_passed + cur_failed + cur_ignored) > 0:
            listed = (list_targets or {}).get(current)
            if listed is None:
                errors.append(
                    f"Target '{current}' used terse output without --list-output; "
                    "re-run with '--format pretty' or supply '--list-output <file>'."
                )
            elif (
                cur_status == "ok"
                and cur_failed == 0
                and cur_ignored == 0
                and cur_filtered == 0
                and cur_passed == len(listed)
            ):
                cur_results = {name: "ok" for name in listed}
            else:
                errors.append(
                    f"Target '{current}' terse output cannot prove individual test status "
                    f"(status={cur_status}, passed={cur_passed}, failed={cur_failed}, "
                    f"ignored={cur_ignored}, filtered={cur_filtered}, listed={len(listed)})."
                )
        prev = runs.get(current)
        if prev is not None:
            merged = dict(prev.results)
            merged.update(cur_results)
            runs[current] = TargetRun(
                target=current,
                results=merged,
                passed=prev.passed + cur_passed,
                failed=prev.failed + cur_failed,
                ignored=prev.ignored + cur_ignored,
                filtered_out=prev.filtered_out + cur_filtered,
                saw_terse=prev.saw_terse or cur_terse,
                summary_status="FAILED"
                if "FAILED" in (prev.summary_status, cur_status)
                else (cur_status or prev.summary_status),
            )
        else:
            runs[current] = TargetRun(
                target=current,
                results=dict(cur_results),
                passed=cur_passed,
                failed=cur_failed,
                ignored=cur_ignored,
                filtered_out=cur_filtered,
                saw_terse=cur_terse,
                summary_status=cur_status,
            )
        current = None
        cur_results = {}
        cur_terse = False
        cur_passed = cur_failed = cur_ignored = cur_filtered = 0
        cur_status = None

    for raw_line in strip_ansi(text).splitlines():
        line = raw_line.strip()
        m_doc = DOCTEST_RE.match(line)
        if m_doc:
            flush()
            current = f"doctest:{m_doc.group(1)}"
            continue
        m_run = RUNNING_RE.match(line)
        if m_run:
            flush()
            current = normalize_target(m_run.group(1), m_run.group(2), m_run.group(3))
            continue
        if current is None:
            continue
        m_test = TEST_LINE_RE.match(line)
        if m_test:
            cur_results[m_test.group(1).strip()] = m_test.group(2)
            continue
        m_sum = SUMMARY_RE.match(line)
        if m_sum:
            cur_status = m_sum.group(1)
            cur_passed += int(m_sum.group(2))
            cur_failed += int(m_sum.group(3))
            cur_ignored += int(m_sum.group(4))
            cur_filtered += int(m_sum.group(6))
            continue
        if TERSE_RE.match(line):
            cur_terse = True

    flush()
    if not runs:
        errors.append("No cargo test target output found in test log.")
    return runs, errors


def build_test_index(
    runs: dict[str, TargetRun],
) -> tuple[dict[str, list[tuple[str, str]]], int]:
    by_name: dict[str, list[tuple[str, str]]] = {}
    total_failed = 0
    for target, run in runs.items():
        total_failed += run.failed
        for name, status in run.results.items():
            by_name.setdefault(name, []).append((target, status))
    return by_name, total_failed


def resolve_test_ref(
    ref: str,
    runs: dict[str, TargetRun],
    by_name: dict[str, list[tuple[str, str]]],
) -> tuple[str | None, str | None]:
    if ref in by_name:
        matches = by_name[ref]
        if len(matches) == 1:
            return matches[0]
        names = ", ".join(t for t, _ in matches)
        return None, f"ambiguous test name '{ref}' (matches targets: {names}; prefix with target::)"
    if "::" in ref:
        prefix, remainder = ref.split("::", 1)
        run = runs.get(prefix)
        if run is not None and remainder in run.results:
            return prefix, run.results[remainder]
    return None, f"unknown test '{ref}' (did not appear in cargo test output)"


def validate_manifest(
    manifest: dict[str, Any],
    raw_text: str,
    runs: dict[str, TargetRun],
    allow_unrelated_failures: bool,
) -> tuple[list[AreaStats], list[dict[str, Any]], set[str], list[str]]:
    errors: list[str] = []
    if "/home/" in raw_text:
        errors.append("Manifest must not contain hardcoded '/home/' paths.")
    if manifest.get("schema_version") != 1:
        errors.append(f"Unsupported schema_version: {manifest.get('schema_version')!r} (expected 1).")

    areas_raw = manifest.get("areas")
    left_out_raw = manifest.get("left_out", [])
    if not isinstance(areas_raw, list) or not areas_raw:
        errors.append("Manifest 'areas' must be a non-empty list.")
        return [], [], set(), errors
    if not isinstance(left_out_raw, list):
        errors.append("Manifest 'left_out' must be a list.")
        return [], [], set(), errors

    by_name, total_failed = build_test_index(runs)
    if total_failed > 0 and not allow_unrelated_failures:
        errors.append(
            f"Cargo test output contains {total_failed} failing test(s); "
            "fix failures before updating coverage."
        )

    seen_area_ids: set[str] = set()
    seen_item_ids: set[str] = set()
    verified_test_refs: set[str] = set()
    stats_list: list[AreaStats] = []

    for area in areas_raw:
        if not isinstance(area, dict):
            errors.append("Each entry in 'areas' must be an object.")
            continue
        aid = area.get("id")
        aname = area.get("name")
        kind = area.get("kind")
        items = area.get("items")
        if not isinstance(aid, str) or not aid:
            errors.append("Area missing non-empty string 'id'.")
            continue
        if aid in seen_area_ids:
            errors.append(f"Duplicate area id '{aid}'.")
        seen_area_ids.add(aid)
        if not isinstance(aname, str) or not aname:
            errors.append(f"Area '{aid}' missing non-empty string 'name'.")
            continue
        if kind not in ("feature", "milestone"):
            errors.append(f"Area '{aid}' has invalid kind {kind!r} (expected 'feature' or 'milestone').")
            continue
        if not isinstance(items, list) or not items:
            errors.append(f"Area '{aid}' must contain a non-empty 'items' list.")
            continue

        verified = partial = missing = 0
        for item in items:
            if not isinstance(item, dict):
                errors.append(f"Area '{aid}' contains non-object item.")
                continue
            iid = item.get("id")
            iname = item.get("name")
            status = item.get("status")
            tests = item.get("tests", [])
            if not isinstance(iid, str) or not iid:
                errors.append(f"Area '{aid}' has item missing non-empty string 'id'.")
                continue
            if iid in seen_item_ids:
                errors.append(f"Duplicate item id '{iid}'.")
            seen_item_ids.add(iid)
            if not isinstance(iname, str) or not iname:
                errors.append(f"Item '{iid}' missing non-empty string 'name'.")
            if status not in ("verified", "partial", "missing"):
                errors.append(f"Item '{iid}' has invalid status {status!r}.")
                continue
            if not isinstance(tests, list) or any(not isinstance(t, str) or not t for t in tests):
                errors.append(f"Item '{iid}' field 'tests' must be a list of non-empty strings.")
                continue
            if len(tests) != len(set(tests)):
                errors.append(f"Item '{iid}' contains duplicate test names in 'tests'.")

            if status == "verified":
                evidence = item.get("evidence")
                has_evidence = (
                    kind == "milestone"
                    and isinstance(evidence, str)
                    and bool(evidence.strip())
                )
                if not tests and not has_evidence:
                    if kind == "milestone":
                        errors.append(
                            f"Verified milestone '{iid}' must list passing 'tests' or non-empty 'evidence'."
                        )
                    else:
                        errors.append(f"Verified item '{iid}' must list at least one passing test.")
                if kind != "milestone" and evidence is not None:
                    errors.append(
                        f"Feature item '{iid}' cannot use 'evidence'; only passing Rust 'tests' are accepted."
                    )
                for ref in tests:
                    target, outcome = resolve_test_ref(ref, runs, by_name)
                    if target is None:
                        errors.append(f"Verified item '{iid}': {outcome}.")
                    elif outcome != "ok":
                        errors.append(
                            f"Verified item '{iid}': test '{ref}' in target '{target}' "
                            f"reported '{outcome}' (expected 'ok')."
                        )
                    else:
                        verified_test_refs.add(f"{target}::{ref.split('::', 1)[1] if ref.startswith(f'{target}::') else ref}")
                verified += 1
            elif status == "partial":
                for ref in tests:
                    target, outcome = resolve_test_ref(ref, runs, by_name)
                    if target is None:
                        errors.append(f"Partial item '{iid}': {outcome}.")
                partial += 1
            else:
                missing += 1

        stats_list.append(
            AreaStats(
                area_id=aid,
                name=aname,
                kind=kind,
                verified=verified,
                partial=partial,
                missing=missing,
                total=verified + partial + missing,
            )
        )

    left_out_clean: list[dict[str, Any]] = []
    for entry in left_out_raw:
        if not isinstance(entry, dict):
            errors.append("Each entry in 'left_out' must be an object.")
            continue
        lid = entry.get("id")
        lname = entry.get("name")
        if not isinstance(lid, str) or not lid or not isinstance(lname, str) or not lname:
            errors.append("Each 'left_out' entry requires non-empty string 'id' and 'name'.")
            continue
        if lid in seen_item_ids:
            errors.append(f"Duplicate id '{lid}' in 'left_out'.")
        seen_item_ids.add(lid)
        left_out_clean.append(entry)

    return stats_list, left_out_clean, verified_test_refs, errors


def format_pct(done: int, total: int) -> str:
    if total <= 0 or done <= 0:
        return "0%"
    if done >= total:
        return "100%"
    return f"{max(1, min(99, round(done * 100 / total)))}%"


def wrap_names(names: list[str], max_chars: int = 96) -> list[str]:
    if not names:
        return []
    lines: list[str] = []
    current = names[0]
    for name in names[1:]:
        candidate = f"{current} · {name}"
        if len(candidate) <= max_chars:
            current = candidate
        else:
            lines.append(current)
            current = name
    lines.append(current)
    return lines


def render_svg(
    manifest: dict[str, Any],
    stats_list: list[AreaStats],
    left_out: list[dict[str, Any]],
    verified_test_count: int,
) -> str:
    title = str(manifest.get("title", "Coverage"))
    main_label = str(manifest.get("main_label", "Parts verified and milestone tasks completed"))
    subtitle_prefix = str(
        manifest.get("subtitle_prefix", "Parts that match CSS & Tailwind CSS v4.x by area")
    )

    feat_verified = sum(s.verified for s in stats_list if s.kind == "feature")
    feat_total = sum(s.total for s in stats_list if s.kind == "feature")
    all_verified = sum(s.verified for s in stats_list)
    all_partial = sum(s.partial for s in stats_list)
    all_total = sum(s.total for s in stats_list)

    feature_areas = sorted(
        (s for s in stats_list if s.kind == "feature"),
        key=lambda s: (-s.ratio, -s.verified, s.name.lower()),
    )
    milestone_areas = sorted(
        (s for s in stats_list if s.kind == "milestone"),
        key=lambda s: (-s.ratio, -s.verified, s.name.lower()),
    )
    width = 900
    pad_x = 28
    inner_w = width - pad_x * 2
    col_gap = 28
    col_w = (inner_w - col_gap) // 2
    rows = math.ceil(len(feature_areas) / 2)
    row_h = 42
    grid_top = 152
    grid_bottom = grid_top + rows * row_h

    milestone_top = grid_bottom + (14 if milestone_areas else 0)
    milestone_block_h = len(milestone_areas) * row_h + (8 if milestone_areas else 0)

    left_out_names = [str(item["name"]) for item in left_out]
    left_out_lines = wrap_names(left_out_names, max_chars=96)
    has_left_out = bool(left_out_lines)
    left_out_top = milestone_top + milestone_block_h + (10 if (has_left_out and not milestone_areas) else 6)
    left_out_block_h = (28 + len(left_out_lines) * 16 + 10) if has_left_out else 0
    footer_y = left_out_top + left_out_block_h + 12
    height = footer_y + 20

    main_bar_y = 92
    main_bar_h = 10
    main_v_w = (inner_w * all_verified / all_total) if all_total else 0.0
    main_p_w = (inner_w * all_partial / all_total) if all_total else 0.0
    overall_pct = format_pct(all_verified, all_total)
    subtitle = f"{subtitle_prefix} · {feat_verified} of {feat_total} verified"

    esc = html.escape
    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" aria-label="{esc(title)}: {all_verified} of {all_total} verified">',
        "<defs>",
        '  <style>',
        '    .t { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif; }',
        '    .m { font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, monospace; }',
        '  </style>',
        f'  <clipPath id="main-bar-clip"><rect x="{pad_x}" y="{main_bar_y}" width="{inner_w}" height="{main_bar_h}" rx="5"/></clipPath>',
    ]
    for idx in range(len(feature_areas)):
        col = idx % 2
        row = idx // 2
        x = pad_x + col * (col_w + col_gap)
        y = grid_top + row * row_h + 22
        parts.append(
            f'  <clipPath id="area-clip-{idx}"><rect x="{x}" y="{y}" width="{col_w}" height="6" rx="3"/></clipPath>'
        )
    for idx in range(len(milestone_areas)):
        y = milestone_top + idx * row_h + 22
        parts.append(
            f'  <clipPath id="ms-clip-{idx}"><rect x="{pad_x}" y="{y}" width="{inner_w}" height="6" rx="3"/></clipPath>'
        )
    parts.extend(
        [
            "</defs>",
            f'<rect x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="12" fill="#0d1117" stroke="#30363d"/>',
            f'<rect x="1" y="1" width="{width - 2}" height="52" rx="11" fill="#11151b"/>',
            f'<rect x="1" y="42" width="{width - 2}" height="12" fill="#11151b"/>',
            f'<line x1="1" y1="53.5" x2="{width - 1}" y2="53.5" stroke="#21262d"/>',
            f'<text x="{pad_x}" y="33" class="t" font-size="17" font-weight="600" fill="#f0f6fc">{esc(title)}</text>',
            f'<rect x="{width - pad_x - 108}" y="16" width="108" height="24" rx="12" fill="#161b22" stroke="#30363d"/>',
            f'<text x="{width - pad_x - 54}" y="32" text-anchor="middle" class="m" font-size="11.5" font-weight="600" fill="#3fb950">{overall_pct} verified</text>',
            f'<text x="{pad_x}" y="81" class="t" font-size="13" font-weight="500" fill="#c9d1d9">{esc(main_label)}</text>',
            f'<text x="{width - pad_x}" y="81" text-anchor="end" class="m" font-size="13" font-weight="600" fill="#f0f6fc">{all_verified} / {all_total}</text>',
            f'<rect x="{pad_x}" y="{main_bar_y}" width="{inner_w}" height="{main_bar_h}" rx="5" fill="#21262d"/>',
            '<g clip-path="url(#main-bar-clip)">',
        ]
    )
    if main_p_w > 0:
        parts.append(
            f'  <rect x="{pad_x + main_v_w:.2f}" y="{main_bar_y}" width="{main_p_w:.2f}" height="{main_bar_h}" fill="#d29922" fill-opacity="0.55"/>'
        )
    if main_v_w > 0:
        parts.append(
            f'  <rect x="{pad_x}" y="{main_bar_y}" width="{main_v_w:.2f}" height="{main_bar_h}" fill="#3fb950"/>'
        )
    parts.append("</g>")
    parts.append(
        f'<text x="{pad_x}" y="122" class="t" font-size="11.5" fill="#8b949e">{esc(subtitle)}</text>'
    )

    legend_x = width - pad_x
    legend_items = [("Missing", "#21262d"), ("Partial", "#d29922"), ("Verified", "#3fb950")]
    for label, color in legend_items:
        text_w = len(label) * 6.5 + 14
        legend_x -= text_w
        parts.append(
            f'<circle cx="{legend_x + 4:.1f}" cy="118" r="3.5" fill="{color}"'
            + (' stroke="#484f58" stroke-width="0.8"' if color == "#21262d" else "")
            + "/>"
        )
        parts.append(
            f'<text x="{legend_x + 11:.1f}" y="122" class="t" font-size="11" fill="#8b949e">{label}</text>'
        )
        legend_x -= 10

    parts.append(f'<line x1="{pad_x}" y1="138.5" x2="{width - pad_x}" y2="138.5" stroke="#21262d"/>')

    for idx, area in enumerate(feature_areas):
        col = idx % 2
        row = idx // 2
        x = pad_x + col * (col_w + col_gap)
        y = grid_top + row * row_h
        bar_y = y + 22
        v_w = (col_w * area.verified / area.total) if area.total else 0.0
        p_w = (col_w * area.partial / area.total) if area.total else 0.0
        pct_text = format_pct(area.verified, area.total)
        ratio_text = f"{area.verified} / {area.total}"
        parts.extend(
            [
                f'<text x="{x}" y="{y + 14}" class="t" font-size="12.5" font-weight="500" fill="#e6edf3">{esc(area.name)}</text>',
                f'<text x="{x + col_w - 44}" y="{y + 14}" text-anchor="end" class="m" font-size="11.5" fill="#8b949e">{ratio_text}</text>',
                f'<text x="{x + col_w}" y="{y + 14}" text-anchor="end" class="m" font-size="11.5" font-weight="600" fill="#c9d1d9">{pct_text}</text>',
                f'<rect x="{x}" y="{bar_y}" width="{col_w}" height="6" rx="3" fill="#21262d"/>',
                f'<g clip-path="url(#area-clip-{idx})">',
            ]
        )
        if p_w > 0:
            parts.append(
                f'  <rect x="{x + v_w:.2f}" y="{bar_y}" width="{p_w:.2f}" height="6" fill="#d29922" fill-opacity="0.55"/>'
            )
        if v_w > 0:
            parts.append(
                f'  <rect x="{x}" y="{bar_y}" width="{v_w:.2f}" height="6" fill="#3fb950"/>'
            )
        parts.append("</g>")

    if milestone_areas:
        parts.append(
            f'<line x1="{pad_x}" y1="{milestone_top - 4.5}" x2="{width - pad_x}" y2="{milestone_top - 4.5}" stroke="#21262d"/>'
        )
        for idx, area in enumerate(milestone_areas):
            y = milestone_top + idx * row_h
            bar_y = y + 22
            v_w = (inner_w * area.verified / area.total) if area.total else 0.0
            p_w = (inner_w * area.partial / area.total) if area.total else 0.0
            pct_text = format_pct(area.verified, area.total)
            ratio_text = f"{area.verified} / {area.total}"
            parts.extend(
                [
                    f'<text x="{pad_x}" y="{y + 14}" class="t" font-size="12.5" font-weight="500" fill="#e6edf3">{esc(area.name)}</text>',
                    f'<text x="{width - pad_x - 44}" y="{y + 14}" text-anchor="end" class="m" font-size="11.5" fill="#8b949e">{ratio_text}</text>',
                    f'<text x="{width - pad_x}" y="{y + 14}" text-anchor="end" class="m" font-size="11.5" font-weight="600" fill="#c9d1d9">{pct_text}</text>',
                    f'<rect x="{pad_x}" y="{bar_y}" width="{inner_w}" height="6" rx="3" fill="#21262d"/>',
                    f'<g clip-path="url(#ms-clip-{idx})">',
                ]
            )
            if p_w > 0:
                parts.append(
                    f'  <rect x="{pad_x + v_w:.2f}" y="{bar_y}" width="{p_w:.2f}" height="6" fill="#d29922" fill-opacity="0.55"/>'
                )
            if v_w > 0:
                parts.append(
                    f'  <rect x="{pad_x}" y="{bar_y}" width="{v_w:.2f}" height="6" fill="#3fb950"/>'
                )
            parts.append("</g>")

    if has_left_out:
        parts.append(
            f'<line x1="{pad_x}" y1="{left_out_top - 4.5}" x2="{width - pad_x}" y2="{left_out_top - 4.5}" stroke="#21262d"/>'
        )
        parts.append(
            f'<text x="{pad_x}" y="{left_out_top + 14}" class="t" font-size="12.5" font-weight="500" fill="#8b949e">Left out</text>'
        )
        parts.append(
            f'<text x="{width - pad_x}" y="{left_out_top + 14}" text-anchor="end" class="m" font-size="11.5" fill="#6e7681">Excluded ({len(left_out)})</text>'
        )
        bar_y = left_out_top + 22
        parts.append(
            f'<rect x="{pad_x}" y="{bar_y}" width="{inner_w}" height="6" rx="3" fill="#161b22" stroke="#30363d" stroke-dasharray="4 3"/>'
        )
        for li, text_line in enumerate(left_out_lines):
            parts.append(
                f'<text x="{pad_x}" y="{bar_y + 20 + li * 16}" class="t" font-size="11" fill="#6e7681">{esc(text_line)}</text>'
            )

    parts.append(
        f'<text x="{pad_x}" y="{footer_y + 8}" class="t" font-size="10.5" fill="#6e7681">'
        f"Source: coverage/manifest.json · {verified_test_count} verified test check(s) referenced · Generated by scripts/coverage_report.py"
        "</text>"
    )
    parts.append("</svg>\n")
    return "\n".join(parts)


def run_cargo_tests(root: Path) -> tuple[str, int]:
    cmd = [
        "cargo",
        "test",
        "--workspace",
        "--all-features",
        "--no-fail-fast",
        "--",
        "--format",
        "pretty",
    ]
    proc = subprocess.run(cmd, cwd=root, capture_output=True, text=True, check=False)
    return f"{proc.stdout}\n{proc.stderr}", proc.returncode


def main(argv: list[str] | None = None) -> int:
    default_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=default_root, help="Repository root directory.")
    parser.add_argument(
        "--manifest",
        type=Path,
        default=None,
        help="Path to manifest JSON (default: <root>/coverage/manifest.json).",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Path to SVG output (default: <root>/.github/assets/coverage.svg).",
    )
    parser.add_argument("--run", action="store_true", help="Run cargo test --workspace --all-features live.")
    parser.add_argument("--test-output", type=Path, default=None, help="Read cargo test output from file.")
    parser.add_argument(
        "--list-output",
        type=Path,
        default=None,
        help="Optional cargo test -- --list output (enables strict terse-log verification).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Validate manifest/tests and verify output SVG is up to date without writing.",
    )
    parser.add_argument(
        "--allow-unrelated-failures",
        action="store_true",
        help="Allow failures in tests not referenced by verified manifest entries.",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    manifest_path = (args.manifest or (root / "coverage" / "manifest.json")).resolve()
    output_path = (args.output or (root / ".github" / "assets" / "coverage.svg")).resolve()

    if args.run and args.test_output is not None:
        print("Error: pass either --run or --test-output, not both.", file=sys.stderr)
        return 2
    if not args.run and args.test_output is None:
        print("Error: must pass --run or --test-output <file>.", file=sys.stderr)
        return 2

    try:
        raw_manifest = manifest_path.read_text(encoding="utf-8")
        manifest = json.loads(raw_manifest)
    except (OSError, json.JSONDecodeError) as exc:
        print(f"Error reading manifest '{manifest_path}': {exc}", file=sys.stderr)
        return 1

    if not isinstance(manifest, dict):
        print("Error: manifest root must be a JSON object.", file=sys.stderr)
        return 1

    list_targets: dict[str, list[str]] | None = None
    if args.list_output is not None:
        try:
            list_targets = parse_list_output(args.list_output.read_text(encoding="utf-8"))
        except OSError as exc:
            print(f"Error reading --list-output: {exc}", file=sys.stderr)
            return 1

    if args.run:
        test_text, rc = run_cargo_tests(root)
        if rc != 0 and not args.allow_unrelated_failures:
            print(f"Error: cargo test exited with status {rc}.", file=sys.stderr)
    else:
        try:
            test_text = args.test_output.read_text(encoding="utf-8")
        except OSError as exc:
            print(f"Error reading --test-output: {exc}", file=sys.stderr)
            return 1
        rc = 0

    runs, parse_errors = parse_test_output(test_text, list_targets)
    stats_list, left_out, verified_refs, val_errors = validate_manifest(
        manifest, raw_manifest, runs, args.allow_unrelated_failures
    )
    all_errors = parse_errors + val_errors
    if all_errors:
        for err in all_errors:
            print(f"ERROR: {err}", file=sys.stderr)
        if args.run and not runs and test_text.strip():
            tail = "\n".join(strip_ansi(test_text).splitlines()[-25:])
            print(f"--- cargo test tail ---\n{tail}", file=sys.stderr)
        return 1
    if rc != 0 and not args.allow_unrelated_failures:
        return 1

    svg = render_svg(manifest, stats_list, left_out, len(verified_refs))
    if "/home/" in svg:
        print("ERROR: generated SVG contains hardcoded '/home/' path.", file=sys.stderr)
        return 1

    feat_v = sum(s.verified for s in stats_list if s.kind == "feature")
    feat_t = sum(s.total for s in stats_list if s.kind == "feature")
    all_v = sum(s.verified for s in stats_list)
    all_p = sum(s.partial for s in stats_list)
    all_m = sum(s.missing for s in stats_list)
    all_t = sum(s.total for s in stats_list)

    if args.check:
        if not output_path.exists():
            print(f"ERROR: SVG output missing at {output_path.name}.", file=sys.stderr)
            return 1
        existing = output_path.read_text(encoding="utf-8")
        if existing != svg:
            print(
                f"ERROR: SVG output '{output_path.name}' is stale; regenerate with scripts/coverage_report.py.",
                file=sys.stderr,
            )
            return 1
        print(
            f"OK: coverage manifest & SVG up to date "
            f"(total {all_v}/{all_t}, features {feat_v}/{feat_t}, partial {all_p}, missing {all_m}, "
            f"left_out {len(left_out)}, verified_tests {len(verified_refs)})."
        )
        return 0

    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(svg, encoding="utf-8")
    print(
        f"Wrote {output_path.name} "
        f"(total {all_v}/{all_t}, features {feat_v}/{feat_t}, partial {all_p}, missing {all_m}, "
        f"left_out {len(left_out)}, verified_tests {len(verified_refs)})."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
