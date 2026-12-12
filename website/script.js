(function () {
  var root = document.documentElement;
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
