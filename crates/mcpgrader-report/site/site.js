// mcpgrader leaderboard: progressive enhancement only. Every page works without this file.
// Theme toggle, copy buttons, and (on the leaderboard) sort, kind/category/official filters and search.
(function () {
  "use strict";
  var root = document.documentElement;

  // ---- theme toggle: system by default; a click pins the opposite of what is showing
  function effectiveTheme() {
    if (root.dataset.theme) return root.dataset.theme;
    return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  function paintToggle() {
    var dark = effectiveTheme() === "dark";
    document.querySelectorAll(".theme-dark-icon").forEach(function (el) { el.classList.toggle("hidden", dark); });
    document.querySelectorAll(".theme-light-icon").forEach(function (el) { el.classList.toggle("hidden", !dark); });
    var btn = document.getElementById("theme-toggle");
    if (btn) btn.setAttribute("aria-label", dark ? "Switch to light theme" : "Switch to dark theme");
  }
  var toggle = document.getElementById("theme-toggle");
  if (toggle) {
    toggle.addEventListener("click", function () {
      var next = effectiveTheme() === "dark" ? "light" : "dark";
      root.dataset.theme = next;
      try { localStorage.setItem("theme", next); } catch (_) {}
      paintToggle();
    });
    paintToggle();
  }

  // ---- copy buttons: <button data-copy="id-of-code-element">
  document.addEventListener("click", function (ev) {
    var btn = ev.target.closest("[data-copy]");
    if (!btn) return;
    var src = document.getElementById(btn.getAttribute("data-copy"));
    if (!src || !navigator.clipboard) return;
    navigator.clipboard.writeText(src.textContent.trim()).then(function () {
      var c = btn.querySelector(".copy-icon"), d = btn.querySelector(".done-icon");
      if (c && d) { c.classList.add("hidden"); d.classList.remove("hidden"); }
      btn.setAttribute("aria-label", "Copied");
      setTimeout(function () {
        if (c && d) { d.classList.add("hidden"); c.classList.remove("hidden"); }
        btn.setAttribute("aria-label", "Copy command");
      }, 1600);
    });
  });

  // ---- leaderboard table
  var table = document.getElementById("lb-table");
  if (!table) return;
  var tbody = table.tBodies[0];
  var rows = Array.prototype.slice.call(tbody.rows);
  var search = document.getElementById("lb-search");
  var countEl = document.getElementById("lb-count");
  var emptyEl = document.getElementById("lb-empty");
  var catBtns = document.querySelectorAll("[data-filter-cat]");
  var kindBtns = document.querySelectorAll("[data-filter-kind]");
  var offBtn = document.querySelector("[data-filter-official]");
  var state = { kind: "", cat: "", q: "", official: false, key: "score", dir: "descending" };

  // Restore from the URL so filtered views are shareable: ?kind=cli&cat=database&q=git&official=1
  var params = new URLSearchParams(location.search);
  // A kind is only honoured when the page has a tab for it, so a stale link never hides every row.
  var wanted = params.get("kind") || "";
  kindBtns.forEach(function (b) { if (wanted && b.dataset.filterKind === wanted) state.kind = wanted; });
  state.cat = params.get("cat") || "";
  state.q = params.get("q") || "";
  state.official = params.get("official") === "1";
  if (search) search.value = state.q;

  function syncUrl() {
    var p = new URLSearchParams();
    if (state.kind) p.set("kind", state.kind);
    if (state.cat) p.set("cat", state.cat);
    if (state.q) p.set("q", state.q);
    if (state.official) p.set("official", "1");
    var qs = p.toString();
    history.replaceState(null, "", location.pathname + (qs ? "?" + qs : "") + location.hash);
  }

  function apply() {
    var q = state.q.trim().toLowerCase(), shown = 0;
    rows.forEach(function (r) {
      var ok = (!state.kind || r.dataset.kind === state.kind) &&
               (!state.cat || r.dataset.cat === state.cat) &&
               (!state.official || r.dataset.official === "true") &&
               (!q || r.dataset.search.indexOf(q) !== -1);
      r.hidden = !ok;
      if (ok) shown++;
    });
    kindBtns.forEach(function (b) { b.setAttribute("aria-pressed", String(b.dataset.filterKind === state.kind)); });
    catBtns.forEach(function (b) { b.setAttribute("aria-pressed", String(b.dataset.filterCat === state.cat)); });
    if (offBtn) offBtn.setAttribute("aria-pressed", String(state.official));
    if (countEl) {
      var noun = " " + (rows.length === 1 ? countEl.dataset.one || "server" : countEl.dataset.many || "servers");
      countEl.textContent = shown === rows.length ? rows.length + noun : shown + " of " + rows.length + noun;
    }
    if (emptyEl) emptyEl.classList.toggle("hidden", shown !== 0);
    syncUrl();
  }

  function sortBy(key, dir) {
    state.key = key; state.dir = dir;
    var mult = dir === "ascending" ? 1 : -1;
    rows.sort(function (a, b) {
      var x = a.dataset[key], y = b.dataset[key];
      var cmp = (key === "name" || key === "changed") ? x.localeCompare(y) : Number(x) - Number(y);
      return cmp * mult || Number(a.dataset.pos) - Number(b.dataset.pos);
    });
    rows.forEach(function (r) { tbody.appendChild(r); });
    table.querySelectorAll("th").forEach(function (th) {
      var b = th.querySelector("[data-sort]");
      if (b && b.dataset.sort === key) th.setAttribute("aria-sort", dir); else th.removeAttribute("aria-sort");
    });
  }

  table.addEventListener("click", function (ev) {
    var b = ev.target.closest("[data-sort]");
    if (!b) return;
    var key = b.dataset.sort;
    // Names sort A-Z first; numbers and dates sort high/new first.
    var first = key === "name" ? "ascending" : "descending";
    var dir = state.key === key ? (state.dir === "ascending" ? "descending" : "ascending") : first;
    sortBy(key, dir);
  });

  kindBtns.forEach(function (b) {
    b.addEventListener("click", function () { state.kind = b.dataset.filterKind; apply(); });
  });
  catBtns.forEach(function (b) {
    b.addEventListener("click", function () { state.cat = b.dataset.filterCat; apply(); });
  });
  if (offBtn) offBtn.addEventListener("click", function () { state.official = !state.official; apply(); });
  if (search) search.addEventListener("input", function () { state.q = search.value; apply(); });
  var reset = document.querySelector("[data-reset]");
  if (reset) reset.addEventListener("click", function () {
    state.kind = ""; state.cat = ""; state.q = ""; state.official = false;
    if (search) search.value = "";
    apply();
  });

  // "/" focuses search, Escape clears it
  document.addEventListener("keydown", function (ev) {
    if (!search) return;
    if (ev.key === "/" && document.activeElement !== search && !/input|textarea|select/i.test(document.activeElement.tagName)) {
      ev.preventDefault(); search.focus();
    } else if (ev.key === "Escape" && document.activeElement === search && search.value) {
      search.value = ""; state.q = ""; apply();
    }
  });

  apply();
})();
