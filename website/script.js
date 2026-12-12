(function () {
  var root = document.documentElement;

  // ---- theme toggle ----
  var toggles = Array.prototype.slice.call(document.querySelectorAll("[data-theme-toggle]"));

  function currentTheme() {
    return root.dataset.theme === "light" ? "light" : "dark";
  }

  function applyTheme(theme, persist) {
    root.dataset.theme = theme;
    if (persist) {
      try { localStorage.setItem("theme", theme); } catch (e) {}
    }
    var next = theme === "light" ? "dark" : "light";
    var label = theme === "light" ? "Light mode" : "Dark mode";
    toggles.forEach(function (btn) {
      btn.setAttribute("aria-label", "Switch to " + next + " mode");
      btn.setAttribute("title", "Switch to " + next + " mode");
      var text = btn.querySelector(".theme-toggle-label");
      if (text) text.textContent = label;
    });
    var meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", theme === "light" ? "#ffffff" : "#0a0a0c");
    var scheme = document.querySelector('meta[name="color-scheme"]');
    if (scheme) scheme.setAttribute("content", theme);
  }

  toggles.forEach(function (btn) {
    btn.addEventListener("click", function () {
      applyTheme(currentTheme() === "light" ? "dark" : "light", true);
    });
  });
  applyTheme(currentTheme(), false);

  // ---- scroll reveals ----
  var items = Array.prototype.slice.call(document.querySelectorAll("[data-reveal]"));
  var reduceMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Stagger rows inside a group (features, models, hero).
  Array.prototype.forEach.call(document.querySelectorAll("[data-reveal-group]"), function (group) {
    var children = group.querySelectorAll("[data-reveal]");
    Array.prototype.forEach.call(children, function (el, i) {
      el.style.setProperty("--reveal-delay", Math.min(i, 6) * 70 + "ms");
    });
  });

  function showEverything() {
    items.forEach(function (el) { el.classList.add("in"); });
    root.classList.remove("js");
    window.__revealReady = true;
  }

  if (reduceMotion || !("IntersectionObserver" in window)) {
    showEverything();
    return;
  }

  window.__revealReady = true;

  var io = new IntersectionObserver(function (entries) {
    entries.forEach(function (entry) {
      if (!entry.isIntersecting) return;
      entry.target.classList.add("in");
      io.unobserve(entry.target);
    });
  }, { threshold: 0.12, rootMargin: "0px 0px -6% 0px" });

  items.forEach(function (el) { io.observe(el); });
})();
