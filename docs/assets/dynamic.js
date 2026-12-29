/* rsswind docs — dynamic version dropdown, coverage hydration, API explorer & search hook */
(() => {
  const PAGE_CHUNK = 150;
  const el = (tag, cls, text) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined) node.textContent = String(text);
    return node;
  };
  const safeUrl = (raw) => {
    const s = String(raw || "").trim();
    if (!s || /^javascript:|^data:|^vbscript:/i.test(s)) return null;
    return /^https?:\/\//i.test(s) || (!s.includes(":") && !s.startsWith("//")) ? s : null;
  };
  const fetchJson = async (url) => {
    try { const r = await fetch(url, { credentials: "same-origin" }); return r.ok ? await r.json() : null; }
    catch { return null; }
  };

  let metaData = null;

  function hydrateVersions(meta) {
    const select = document.querySelector("[data-version-select]");
    if (!select || !meta || !Array.isArray(meta.versions) || !meta.versions.length) return;
    select.textContent = "";
    meta.versions.forEach((v) => {
      const url = safeUrl(v.url) || "";
      const opt = el("option", "", v.label || v.version || "current");
      opt.value = v.is_current ? "__current__" : url;
      if (v.is_current) opt.selected = true;
      select.appendChild(opt);
    });
    if (meta.has_rustdoc) {
      const opt = el("option", "", "Full rustdoc \u2197");
      opt.value = safeUrl("rustdoc/rsswind/index.html") || "";
      if (opt.value) select.appendChild(opt);
    }
    select.addEventListener("change", () => {
      const val = select.value;
      if (!val || val === "__current__") return;
      const target = safeUrl(val);
      if (target) window.location.href = target;
    });
  }

  function hydrateCoverage(cov) {
    const root = document.querySelector("[data-coverage-root]");
    if (!root || !cov || typeof cov.verified !== "number") return;
    const setTxt = (sel, txt) => {
      const node = root.querySelector(sel) || document.querySelector(sel);
      if (node) node.textContent = txt;
    };
    setTxt("[data-cov-total]", `${cov.verified} / ${cov.total}`);
    setTxt("[data-cov-pct]", `Canonical coverage verified (${cov.pct}%)`);
    setTxt(
      "[data-cov-summary]",
      `${cov.features_verified}/${cov.features_total} features, ${cov.milestones_verified}/${cov.milestones_total} milestones, ${cov.partial_count} partial, ${cov.excluded_count} excluded.`
    );
    const bars = root.querySelector("[data-cov-bars]");
    if (!bars || !Array.isArray(cov.areas)) return;
    bars.textContent = "";
    cov.areas.forEach((area) => {
      const row = el("div", "cov-row");
      row.appendChild(el("span", "cov-label", area.name));
      const track = el("div", "cov-track");
      const fill = el("div", area.pct >= 100 ? "cov-fill cov-fill--ok" : "cov-fill");
      const pct = Math.max(0, Math.min(100, Number(area.pct) || 0));
      fill.style.width = `${pct}%`;
      track.appendChild(fill);
      row.appendChild(track);
      row.appendChild(el("span", "cov-count tabular", `${area.verified}/${area.total} (${pct}%)`));
      bars.appendChild(row);
    });
  }

  function registerSearchItems(data) {
    if (typeof window.RSSWIND_ADD_SEARCH_ITEMS !== "function" || !Array.isArray(data.items)) return;
    const mapped = data.items.map((it) => ({
      title: it.path || it.name,
      section: `${it.crate} \u00b7 ${it.kind}`,
      tags: `${it.name} ${it.module || ""} ${it.summary || ""}`,
      page: safeUrl(it.url) || "api-reference.html#api-explorer",
    }));
    window.RSSWIND_ADD_SEARCH_ITEMS(mapped);
  }

  function renderApiExplorer(data) {
    const mount = document.querySelector("[data-api-explorer]");
    if (!mount || !data || !Array.isArray(data.items)) return;
    const items = data.items;
    const crates = Array.from(new Set(items.map((i) => i.crate).filter(Boolean))).sort();
    const kinds = Array.from(new Set(items.map((i) => i.kind).filter(Boolean))).sort();
    let activeCrate = "all";
    let activeKind = "all";
    let query = "";
    let limit = PAGE_CHUNK;

    mount.textContent = "";
    const head = el("div", "api-meta-bar");
    const countLabel = el("span", "muted tabular", "");
    head.appendChild(countLabel);
    if (metaData?.has_rustdoc && crates.length) {
      const rustdocHref = safeUrl(`rustdoc/${crates[0]}/index.html`);
      if (rustdocHref) {
        const btn = el("a", "btn-glass", "Full rustdoc \u2197");
        btn.href = rustdocHref;
        head.appendChild(btn);
      }
    }

    const controls = el("div", "api-controls");
    const search = el("input", "api-search");
    search.type = "search";
    search.placeholder = "Filter items by name, module, path, or summary...";
    search.setAttribute("aria-label", "Filter public API items");
    controls.appendChild(search);

    const makeChips = (labels, current, onPick) => {
      const row = el("div", "api-filter-row");
      ["all", ...labels].forEach((name) => {
        const btn = el("button", name === current ? "api-chip is-active" : "api-chip", name);
        btn.type = "button";
        btn.addEventListener("click", () => {
          onPick(name);
          Array.from(row.children).forEach((c) => c.classList.toggle("is-active", c === btn));
          limit = PAGE_CHUNK;
          draw();
        });
        row.appendChild(btn);
      });
      return row;
    };

    const crateRow = makeChips(crates, activeCrate, (v) => { activeCrate = v; });
    const kindRow = makeChips(kinds, activeKind, (v) => { activeKind = v; });
    controls.append(crateRow, kindRow);

    const listHost = el("div", "api-groups");
    const moreBtn = el("button", "api-more-btn", "Show more");
    moreBtn.type = "button";
    moreBtn.addEventListener("click", () => {
      limit += PAGE_CHUNK;
      draw();
    });
    mount.append(controls, head, listHost, moreBtn);

    function draw() {
      const q = query.trim().toLowerCase();
      const matched = items.filter((it) => {
        if (activeCrate !== "all" && it.crate !== activeCrate) return false;
        if (activeKind !== "all" && it.kind !== activeKind) return false;
        if (!q) return true;
        return `${it.name} ${it.module} ${it.path} ${it.summary}`.toLowerCase().includes(q);
      });
      countLabel.textContent = `Showing ${Math.min(matched.length, limit)} of ${matched.length} matching (${items.length} public items across ${crates.length} crates)`;
      listHost.textContent = "";
      const slice = matched.slice(0, limit);
      if (!slice.length) {
        listHost.appendChild(el("p", "muted", "No API items match the current filters."));
        moreBtn.hidden = true;
        return;
      }
      const groups = new Map();
      slice.forEach((it) => {
        const key = it.module ? `${it.crate}::${it.module}` : it.crate;
        if (!groups.has(key)) groups.set(key, []);
        groups.get(key).push(it);
      });
      groups.forEach((rows, key) => {
        const details = el("details", "api-group");
        details.open = q.length > 0 || groups.size <= 3;
        const summary = el("summary", "");
        summary.appendChild(el("code", "", key));
        summary.appendChild(el("span", "muted tabular", `${rows.length}`));
        details.appendChild(summary);
        rows.forEach((it) => {
          const row = el("div", "api-item-row");
          row.appendChild(el("span", `api-kind api-kind--${it.kind}`, it.kind));
          const href = safeUrl(it.url);
          if (href) {
            const link = el("a", "api-item-name", it.name);
            link.href = href;
            row.appendChild(link);
          } else {
            row.appendChild(el("code", "api-item-name", it.name));
          }
          if (it.summary) row.appendChild(el("span", "api-item-summary", it.summary));
          details.appendChild(row);
        });
        listHost.appendChild(details);
      });
      moreBtn.hidden = matched.length <= limit;
      if (!moreBtn.hidden) moreBtn.textContent = `Show more (${matched.length - limit} remaining)`;
    }

    search.addEventListener("input", () => {
      query = search.value;
      limit = PAGE_CHUNK;
      draw();
    });
    draw();
  }

  async function init() {
    metaData = await fetchJson("assets/meta.json");
    if (metaData) hydrateVersions(metaData);
    const cov = document.querySelector("[data-coverage-root]") ? await fetchJson("assets/coverage.json") : null;
    if (cov) hydrateCoverage(cov);
    const api = await fetchJson("assets/api-index.json");
    if (api) {
      registerSearchItems(api);
      renderApiExplorer(api);
    }
  }

  init();
})();
