/* rsswind docs — tiny progressive enhancement (theme, copy, drawer, search, TOC) */
(() => {
  const root = document.documentElement;
  const THEME_KEY = "rsswind-theme";
  const modes = ["system", "light", "dark"];
  const icons = {
    system: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></svg>',
    light: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>',
    dark: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>'
  };

  function applyTheme(mode) {
    if (mode === "light" || mode === "dark") {
      root.setAttribute("data-theme", mode);
    } else {
      root.removeAttribute("data-theme");
      mode = "system";
    }
    const btn = document.querySelector("[data-theme-toggle]");
    if (btn) {
      btn.innerHTML = icons[mode];
      btn.setAttribute("aria-label", `Theme: ${mode}`);
      btn.title = `Theme: ${mode} (click to cycle)`;
    }
  }

  let current = "system";
  try {
    current = localStorage.getItem(THEME_KEY) || "system";
  } catch { /* private mode */ }
  applyTheme(current);

  const themeBtn = document.querySelector("[data-theme-toggle]");
  if (themeBtn) {
    themeBtn.addEventListener("click", () => {
      current = modes[(modes.indexOf(current) + 1) % modes.length];
      try { localStorage.setItem(THEME_KEY, current); } catch { /* ignore */ }
      applyTheme(current);
    });
  }

  // Mobile sidebar drawer
  const sidebar = document.querySelector("[data-sidebar]");
  const backdrop = document.querySelector("[data-drawer-backdrop]");
  const menuBtn = document.querySelector("[data-menu-toggle]");
  const setDrawer = (open) => {
    if (!sidebar || !backdrop || !menuBtn) return;
    sidebar.classList.toggle("is-open", open);
    backdrop.classList.toggle("is-open", open);
    menuBtn.setAttribute("aria-expanded", String(open));
  };
  if (menuBtn) menuBtn.addEventListener("click", () => setDrawer(!sidebar.classList.contains("is-open")));
  if (backdrop) backdrop.addEventListener("click", () => setDrawer(false));

  // Copy code buttons
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const code = btn.closest(".code-wrap")?.querySelector("pre")?.textContent || "";
      try {
        await navigator.clipboard.writeText(code);
        btn.textContent = "Copied";
        setTimeout(() => { btn.textContent = "Copy"; }, 1400);
      } catch {
        btn.textContent = "Press Ctrl+C";
        setTimeout(() => { btn.textContent = "Copy"; }, 1600);
      }
    });
  });

  // Search dialog
  const dialog = document.querySelector("[data-search-dialog]");
  const input = document.querySelector("[data-search-input]");
  const results = document.querySelector("[data-search-results]");
  const index = Array.isArray(window.RSSWIND_SEARCH) ? window.RSSWIND_SEARCH : [];
  const safeHref = (url) => {
    const s = String(url || "").trim();
    if (!s || /^javascript:/i.test(s) || /^data:/i.test(s) || /^vbscript:/i.test(s)) return "#";
    return s;
  };
  window.RSSWIND_ADD_SEARCH_ITEMS = (items) => {
    if (!Array.isArray(items) || !items.length) return;
    items.forEach((item) => {
      if (item && item.title && item.page) index.push(item);
    });
    if (dialog?.open && input) renderResults(input.value);
  };

  function renderResults(query) {
    if (!results) return;
    const q = query.trim().toLowerCase();
    const hits = q
      ? index
          .filter((item) => `${item.title} ${item.section} ${item.tags}`.toLowerCase().includes(q))
          .slice(0, 40)
      : index.slice(0, 8);
    results.innerHTML = "";
    if (!hits.length) {
      const empty = document.createElement("div");
      empty.className = "search-empty";
      empty.textContent = `No results for "${query.trim()}"`;
      results.appendChild(empty);
      return;
    }
    hits.forEach((item) => {
      const link = document.createElement("a");
      link.className = "search-item";
      link.href = safeHref(item.page);
      const title = document.createElement("span");
      title.textContent = item.title;
      const meta = document.createElement("small");
      meta.textContent = item.section;
      link.append(title, meta);
      link.addEventListener("click", () => dialog?.close());
      results.appendChild(link);
    });
  }

  function openSearch() {
    if (!dialog || !input) return;
    renderResults(input.value);
    if (!dialog.open) dialog.showModal();
    input.focus();
  }

  document.querySelectorAll("[data-search-open]").forEach((btn) => btn.addEventListener("click", openSearch));
  if (input) input.addEventListener("input", () => renderResults(input.value));
  if (dialog) dialog.addEventListener("click", (e) => { if (e.target === dialog) dialog.close(); });

  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      openSearch();
    } else if (
      e.key === "/" &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.altKey &&
      !/INPUT|TEXTAREA|SELECT/.test(document.activeElement?.tagName || "") &&
      !document.activeElement?.isContentEditable
    ) {
      e.preventDefault();
      openSearch();
    } else if (e.key === "Escape") {
      setDrawer(false);
    }
  });

  // Active TOC scroll highlight
  const tocLinks = Array.from(document.querySelectorAll(".toc-link"));
  if (tocLinks.length && "IntersectionObserver" in window) {
    const sections = tocLinks
      .map((a) => {
        const href = a.getAttribute("href");
        return href?.startsWith("#") ? document.getElementById(href.slice(1)) : null;
      })
      .filter(Boolean);
    const observer = new IntersectionObserver((entries) => {
      const visible = entries.find((entry) => entry.isIntersecting);
      if (!visible) return;
      tocLinks.forEach((a) => a.classList.toggle("is-active", a.getAttribute("href") === `#${visible.target.id}`));
    }, { rootMargin: "-20% 0px -65% 0px" });
    sections.forEach((el) => observer.observe(el));
  }
})();
