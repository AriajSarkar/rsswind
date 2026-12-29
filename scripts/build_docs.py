#!/usr/bin/env python3
"""Zero-dependency generator assembling `_site/` with dynamic meta, coverage, and API JSON."""

from __future__ import annotations

import argparse
import html
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

from docs_rustdoc import build_api_index, copy_workspace_rustdoc


TAG_RE = re.compile(r"^v?(\d+)\.(\d+)\.(\d+)(?:-[0-9A-Za-z.-]+)?$")
REPO_ROOT = Path(__file__).resolve().parent.parent


def _parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build rsswind static + dynamic docs site.")
    parser.add_argument("--out", default="_site", help="Output directory (default: _site)")
    parser.add_argument("--doc-dir", default=None, help="Explicit rustdoc output directory")
    parser.add_argument(
        "--with-rustdoc",
        action="store_true",
        help="Copy workspace rustdoc output into <out>/rustdoc",
    )
    return parser.parse_args()


def _read_workspace_info() -> tuple[str, list[str], str]:
    cargo_toml = tomllib.loads((REPO_ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    pkg = cargo_toml.get("package", {})
    version, repo_url = str(pkg.get("version", "0.0.0")), str(pkg.get("repository", "")).rstrip("/")
    crate_names: list[str] = []
    for member in cargo_toml.get("workspace", {}).get("members", ["."]):
        member_toml = REPO_ROOT / member / "Cargo.toml"
        name = tomllib.loads(member_toml.read_text(encoding="utf-8")).get("package", {}).get("name") if member_toml.is_file() else None
        if isinstance(name, str) and name:
            crate_names.append(name.replace("-", "_"))
    return version, crate_names, repo_url


def _detect_doc_dir(explicit: str | None) -> Path | None:
    if explicit:
        path = Path(explicit).resolve()
        return path if path.is_dir() else None
    try:
        proc = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=REPO_ROOT, check=True, capture_output=True, text=True)
        target_dir = json.loads(proc.stdout).get("target_directory")
        if isinstance(target_dir, str) and (Path(target_dir) / "doc").is_dir():
            return Path(target_dir) / "doc"
    except (OSError, subprocess.SubprocessError, json.JSONDecodeError):
        pass
    return REPO_ROOT / "target" / "doc" if (REPO_ROOT / "target" / "doc").is_dir() else None


def _run_git(*args: str) -> str:
    try:
        proc = subprocess.run(
            ["git", *args],
            cwd=REPO_ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        return proc.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def _semver_key(ver: str) -> tuple[int, int, int, int, str]:
    clean = ver.lstrip("v")
    core, sep, pre = clean.partition("-")
    parts = core.split(".")
    nums = [int(p) if p.isdigit() else 0 for p in (parts + ["0", "0", "0"])[:3]]
    return (nums[0], nums[1], nums[2], 0 if sep else 1, pre)


def _github_repo_slug(repo_url: str) -> str:
    env_repo = os.environ.get("GITHUB_REPOSITORY", "").strip()
    if env_repo and "/" in env_repo:
        return env_repo
    marker = "github.com/"
    if marker in repo_url:
        return repo_url.split(marker, 1)[1].strip("/").removesuffix(".git")
    return ""


def _fetch_json(url: str, token: str) -> list[dict] | None:
    headers = {"Accept": "application/vnd.github+json", "User-Agent": "rsswind-docs-builder"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = Request(url, headers=headers)
    try:
        with urlopen(req, timeout=5) as resp:
            data = json.loads(resp.read().decode("utf-8"))
            return data if isinstance(data, list) else None
    except (HTTPError, URLError, TimeoutError, json.JSONDecodeError, OSError):
        return None


def _collect_versions(current_ver: str, git_ref: str, repo_slug: str, has_rustdoc: bool) -> tuple[list[dict], str]:
    api_url = os.environ.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    source = "git"
    discovered: dict[str, dict] = {}

    if repo_slug:
        tags_data = _fetch_json(f"{api_url}/repos/{repo_slug}/tags?per_page=100", token)
        releases_data = _fetch_json(f"{api_url}/repos/{repo_slug}/releases?per_page=100", token)
        prerelease_tags: set[str] = set()
        if releases_data is not None:
            for rel in releases_data:
                if rel.get("prerelease") and isinstance(rel.get("tag_name"), str):
                    prerelease_tags.add(rel["tag_name"])
        if tags_data is not None:
            source = "github-api"
            for entry in tags_data:
                tag = entry.get("name")
                if not isinstance(tag, str) or not TAG_RE.match(tag):
                    continue
                ver = tag.lstrip("v")
                discovered[ver] = _tag_entry(ver, tag, repo_slug, tag in prerelease_tags or "-" in ver)

    if not discovered:
        raw_tags = _run_git("tag", "--sort=-v:refname")
        for tag in raw_tags.splitlines():
            tag = tag.strip()
            if not tag or not TAG_RE.match(tag):
                continue
            ver = tag.lstrip("v")
            discovered[ver] = _tag_entry(ver, tag, repo_slug, "-" in ver)

    norm_ref = git_ref.removeprefix("refs/tags/").removeprefix("refs/heads/")
    is_dev = norm_ref not in (f"v{current_ver}", current_ver, "main", "master")
    current_label = f"{current_ver} (dev)" if is_dev else f"{current_ver} (latest)"
    current_entry = {
        "label": current_label,
        "version": current_ver,
        "tag": norm_ref or f"v{current_ver}",
        "url": "rustdoc/rsswind/index.html" if has_rustdoc else "api-reference.html",
        "release_url": f"https://github.com/{repo_slug}/releases/tag/v{current_ver}" if repo_slug else "",
        "is_current": True,
        "is_prerelease": is_dev or "-" in current_ver,
    }
    ordered_tags = [
        e for e in sorted(discovered.values(), key=lambda e: _semver_key(e["version"]), reverse=True)
        if is_dev or e["version"] != current_ver
    ]
    return [current_entry, *ordered_tags], source


def _tag_entry(ver: str, tag: str, repo_slug: str, is_prerelease: bool) -> dict:
    return {
        "label": ver,
        "version": ver,
        "tag": tag,
        "url": f"https://docs.rs/rsswind/{ver}",
        "release_url": f"https://github.com/{repo_slug}/releases/tag/{tag}" if repo_slug else "",
        "is_current": False,
        "is_prerelease": is_prerelease,
    }


def _build_coverage_json() -> dict:
    manifest_path = REPO_ROOT / "coverage" / "manifest.json"
    if not manifest_path.is_file():
        return {"areas": [], "partial": [], "left_out": []}
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    areas_out: list[dict] = []
    partial_out: list[dict] = []
    verified = total = feat_ver = feat_tot = ms_ver = ms_tot = 0

    for area in manifest.get("areas", []):
        items = area.get("items", [])
        a_tot = len(items)
        a_ver = sum(1 for item in items if item.get("status") == "verified")
        verified += a_ver
        total += a_tot
        if area.get("kind") == "milestone":
            ms_ver += a_ver
            ms_tot += a_tot
        else:
            feat_ver += a_ver
            feat_tot += a_tot
            areas_out.append({
                "id": area.get("id", ""),
                "name": area.get("name", ""),
                "kind": area.get("kind", "feature"),
                "verified": a_ver,
                "total": a_tot,
                "pct": round((a_ver * 100.0) / a_tot, 1) if a_tot else 0.0,
            })
        for item in items:
            if item.get("status") == "partial":
                partial_out.append({
                    "id": item.get("id", ""),
                    "area": area.get("name", ""),
                    "name": item.get("name", ""),
                    "note": item.get("note", ""),
                })

    left_out = manifest.get("left_out", [])
    return {
        "verified": verified,
        "total": total,
        "pct": round((verified * 100.0) / total) if total else 0,
        "features_verified": feat_ver,
        "features_total": feat_tot,
        "milestones_verified": ms_ver,
        "milestones_total": ms_tot,
        "partial_count": len(partial_out),
        "excluded_count": len(left_out),
        "areas": areas_out,
        "partial": partial_out,
        "left_out": left_out,
    }


def _inject_version_option(out_dir: Path, label: str) -> int:
    placeholder = '<option value="">Latest</option>'
    replacement = f'<option value="">{html.escape(label)}</option>'
    updated = 0
    for page in sorted(out_dir.glob("*.html")):
        text = page.read_text(encoding="utf-8")
        if placeholder in text:
            page.write_text(text.replace(placeholder, replacement), encoding="utf-8")
            updated += 1
    return updated


def main() -> int:
    args = _parse_args()
    out_dir = Path(args.out)
    if not out_dir.is_absolute():
        out_dir = REPO_ROOT / out_dir

    version, crate_names, repo_url = _read_workspace_info()
    repo_slug = _github_repo_slug(repo_url)
    raw_ref = os.environ.get("GITHUB_REF_NAME") or os.environ.get("GITHUB_REF") or _run_git("rev-parse", "--abbrev-ref", "HEAD") or "dev"
    git_ref = raw_ref.removeprefix("refs/tags/").removeprefix("refs/heads/")
    git_sha = _run_git("rev-parse", "--short", "HEAD")

    if out_dir.exists():
        shutil.rmtree(out_dir)
    shutil.copytree(REPO_ROOT / "docs", out_dir)
    assets_dir = out_dir / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)

    doc_dir = _detect_doc_dir(args.doc_dir)
    has_rustdoc = False
    if args.with_rustdoc and doc_dir is not None:
        has_rustdoc = copy_workspace_rustdoc(doc_dir, out_dir, crate_names)

    versions, source = _collect_versions(version, git_ref, repo_slug, has_rustdoc)
    _inject_version_option(out_dir, versions[0]["label"])
    meta = {
        "version": version,
        "git_ref": git_ref,
        "git_sha": git_sha,
        "generated_from": source,
        "has_rustdoc": has_rustdoc,
        "versions": versions,
    }
    coverage = _build_coverage_json()
    api_index = (
        build_api_index(doc_dir, crate_names, has_rustdoc)
        if doc_dir is not None
        else {"crates": [], "total_items": 0, "has_rustdoc": False, "crate_counts": {}, "kind_counts": {}, "items": []}
    )

    (assets_dir / "meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    (assets_dir / "coverage.json").write_text(json.dumps(coverage, indent=2) + "\n", encoding="utf-8")
    (assets_dir / "api-index.json").write_text(json.dumps(api_index, separators=(",", ":")) + "\n", encoding="utf-8")

    print(
        f"built {out_dir.name}: version={version} source={source} tags={len(versions) - 1} "
        f"coverage={coverage['verified']}/{coverage['total']} api_items={api_index['total_items']} "
        f"crates={len(api_index['crates'])} has_rustdoc={has_rustdoc}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
