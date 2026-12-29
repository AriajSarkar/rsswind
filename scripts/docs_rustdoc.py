#!/usr/bin/env python3
"""Parse rustdoc HTML output into structured JSON API entries (stdlib only)."""

from __future__ import annotations

from collections import Counter
from html.parser import HTMLParser
from pathlib import Path
import shutil


SHARED_DOC_DIRS = ("static.files", "trait.impl", "type.impl", "search.desc", "src")
SHARED_DOC_FILES = ("crates.js", "src-files.js", "settings.html", "help.html")


class AllItemsParser(HTMLParser):
    """Extracts item kind, path, and relative href from `<crate>/all.html`."""

    def __init__(self) -> None:
        super().__init__()
        self.current_kind: str | None = None
        self.in_list = False
        self.in_link = False
        self.cur_href = ""
        self.cur_text: list[str] = []
        self.items: list[tuple[str, str, str]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        if tag == "h3":
            hid = attr_map.get("id") or ""
            self.current_kind = _normalize_section_kind(hid)
        elif tag == "ul" and "all-items" in (attr_map.get("class") or "").split():
            self.in_list = True
        elif tag == "a" and self.in_list and self.current_kind:
            self.in_link = True
            self.cur_href = attr_map.get("href") or ""
            self.cur_text = []

    def handle_data(self, data: str) -> None:
        if self.in_link:
            self.cur_text.append(data)

    def handle_endtag(self, tag: str) -> None:
        if tag == "a" and self.in_link:
            path = "".join(self.cur_text).strip()
            if path and self.cur_href and self.current_kind:
                self.items.append((self.current_kind, path, self.cur_href))
            self.in_link = False
            self.cur_href = ""
            self.cur_text = []
        elif tag == "ul" and self.in_list:
            self.in_list = False


class SummaryParser(HTMLParser):
    """Extracts short item summaries from rustdoc `index.html` item tables."""

    def __init__(self) -> None:
        super().__init__()
        self.in_item_table = False
        self.in_dt = False
        self.in_dd = False
        self.cur_href = ""
        self.cur_dd: list[str] = []
        self.summaries: dict[str, str] = {}

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        cls = (attr_map.get("class") or "").split()
        if tag == "dl" and "item-table" in cls:
            self.in_item_table = True
        elif tag == "dt" and self.in_item_table:
            self.in_dt = True
            self.cur_href = ""
        elif tag == "a" and self.in_dt and not self.cur_href:
            self.cur_href = attr_map.get("href") or ""
        elif tag == "dd" and self.in_item_table:
            self.in_dd = True
            self.cur_dd = []

    def handle_data(self, data: str) -> None:
        if self.in_dd:
            self.cur_dd.append(data)

    def handle_endtag(self, tag: str) -> None:
        if tag == "dt":
            self.in_dt = False
        elif tag == "dd" and self.in_dd:
            self.in_dd = False
            if self.cur_href:
                text = " ".join("".join(self.cur_dd).split())
                if text:
                    self.summaries[self.cur_href] = _trim_summary(text)
            self.cur_href = ""
            self.cur_dd = []
        elif tag == "dl" and self.in_item_table:
            self.in_item_table = False


class ModuleDescParser(HTMLParser):
    """Extracts module-level summary and submodule list from `<dir>/index.html`."""

    def __init__(self) -> None:
        super().__init__()
        self.in_top_doc = False
        self.top_depth = 0
        self.doc_text: list[str] = []
        self.in_mod_table = False
        self.submodules: list[tuple[str, str]] = []
        self.cur_href = ""
        self.cur_name: list[str] = []
        self.in_mod_link = False

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        cls = (attr_map.get("class") or "").split()
        if tag == "div" and "docblock" in cls and not self.doc_text:
            self.in_top_doc = True
            self.top_depth = 1
            return
        if self.in_top_doc and tag == "div":
            self.top_depth += 1
        if tag == "h2" and attr_map.get("id") == "modules":
            self.in_mod_table = True
        elif tag == "dl" and self.in_mod_table and "item-table" not in cls:
            self.in_mod_table = False
        elif tag == "a" and self.in_mod_table and "mod" in cls:
            self.in_mod_link = True
            self.cur_href = attr_map.get("href") or ""
            self.cur_name = []

    def handle_data(self, data: str) -> None:
        if self.in_top_doc:
            self.doc_text.append(data)
        if self.in_mod_link:
            self.cur_name.append(data)

    def handle_endtag(self, tag: str) -> None:
        if self.in_top_doc and tag == "div":
            self.top_depth -= 1
            if self.top_depth <= 0:
                self.in_top_doc = False
        if tag == "a" and self.in_mod_link:
            name = "".join(self.cur_name).strip()
            if name and self.cur_href:
                self.submodules.append((name, self.cur_href))
            self.in_mod_link = False
        if tag == "dl" and self.in_mod_table:
            self.in_mod_table = False

    def first_line(self) -> str:
        raw = " ".join("".join(self.doc_text).split())
        return _trim_summary(raw.split(". ", 1)[0].rstrip(".") + ".") if raw else ""


def _normalize_section_kind(section_id: str) -> str | None:
    return {
        "structs": "struct",
        "enums": "enum",
        "traits": "trait",
        "functions": "fn",
        "macros": "macro",
        "constants": "constant",
        "types": "type",
        "unions": "union",
        "statics": "static",
    }.get(section_id)


def _trim_summary(text: str, limit: int = 160) -> str:
    if len(text) <= limit:
        return text
    cut = text[: limit - 1].rsplit(" ", 1)[0].rstrip(" ,;:")
    return f"{cut}…"


def _collect_summaries(crate_dir: Path) -> tuple[dict[str, str], list[tuple[str, str, str]]]:
    summaries: dict[str, str] = {}
    modules: list[tuple[str, str, str]] = []
    visited: set[Path] = set()
    queue: list[tuple[str, Path]] = [("", crate_dir)]

    while queue:
        mod_prefix, cur_dir = queue.pop(0)
        resolved = cur_dir.resolve()
        if resolved in visited:
            continue
        visited.add(resolved)
        index_html = cur_dir / "index.html"
        if not index_html.is_file():
            continue
        html = index_html.read_text(encoding="utf-8", errors="ignore")
        rel_dir = cur_dir.relative_to(crate_dir).as_posix()
        rel_prefix = "" if rel_dir == "." else f"{rel_dir}/"

        sp = SummaryParser()
        sp.feed(html)
        for href, desc in sp.summaries.items():
            if not href.startswith(("http://", "https://", "/")):
                summaries[f"{rel_prefix}{href}"] = desc

        mp = ModuleDescParser()
        mp.feed(html)
        if mod_prefix:
            modules.append((mod_prefix, mp.first_line(), f"{rel_prefix}index.html"))
        for sub_name, sub_href in mp.submodules:
            if not sub_href.endswith("/index.html"):
                continue
            sub_dir = cur_dir / sub_href.rsplit("/", 1)[0]
            if sub_dir.is_dir():
                full_mod = f"{mod_prefix}::{sub_name}" if mod_prefix else sub_name
                queue.append((full_mod, sub_dir))

    return summaries, modules


def build_api_index(doc_dir: Path, crate_names: list[str], with_rustdoc: bool) -> dict:
    """Builds the structured `api-index.json` payload from generated rustdoc HTML."""
    items: list[dict[str, str]] = []
    crate_counts: Counter[str] = Counter()
    kind_counts: Counter[str] = Counter()
    available_crates: list[str] = []

    for crate in crate_names:
        crate_dir = doc_dir / crate
        all_html = crate_dir / "all.html"
        if not all_html.is_file():
            continue
        available_crates.append(crate)
        summaries, modules = _collect_summaries(crate_dir)

        for mod_path, desc, rel_url in modules:
            url = f"rustdoc/{crate}/{rel_url}" if with_rustdoc else f"https://docs.rs/{crate}/latest/{crate}/{rel_url}"
            items.append({
                "crate": crate,
                "module": mod_path,
                "kind": "mod",
                "name": mod_path.rsplit("::", 1)[-1],
                "path": f"{crate}::{mod_path}",
                "summary": desc,
                "url": url,
            })
            crate_counts[crate] += 1
            kind_counts["mod"] += 1

        ap = AllItemsParser()
        ap.feed(all_html.read_text(encoding="utf-8", errors="ignore"))
        for kind, rel_path, rel_href in ap.items:
            parts = rel_path.split("::")
            module = "::".join(parts[:-1]) if len(parts) > 1 else ""
            name = parts[-1]
            url = f"rustdoc/{crate}/{rel_href}" if with_rustdoc else f"https://docs.rs/{crate}/latest/{crate}/{rel_href}"
            items.append({
                "crate": crate,
                "module": module,
                "kind": kind,
                "name": name,
                "path": f"{crate}::{rel_path}",
                "summary": summaries.get(rel_href, ""),
                "url": url,
            })
            crate_counts[crate] += 1
            kind_counts[kind] += 1

    items.sort(key=lambda e: (e["crate"], e["module"], e["kind"], e["name"]))
    return {
        "crates": available_crates,
        "total_items": len(items),
        "has_rustdoc": with_rustdoc and bool(available_crates),
        "crate_counts": dict(sorted(crate_counts.items())),
        "kind_counts": dict(sorted(kind_counts.items())),
        "items": items,
    }


def copy_workspace_rustdoc(doc_dir: Path, out_dir: Path, crate_names: list[str]) -> bool:
    """Copies only workspace crate rustdoc output and shared static assets into `out_dir/rustdoc`."""
    dest_root = out_dir / "rustdoc"
    if dest_root.exists():
        shutil.rmtree(dest_root)
    copied_any = False
    for crate in crate_names:
        src = doc_dir / crate
        if src.is_dir():
            shutil.copytree(src, dest_root / crate)
            copied_any = True
    if not copied_any:
        return False
    for name in SHARED_DOC_DIRS:
        src = doc_dir / name
        if src.is_dir():
            shutil.copytree(src, dest_root / name)
    for name in SHARED_DOC_FILES:
        src = doc_dir / name
        if src.is_file():
            shutil.copy2(src, dest_root / name)
    return True
