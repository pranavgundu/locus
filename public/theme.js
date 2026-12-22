// Runs before the page is first drawn, so a saved theme never flashes the system's. The app takes over
// from here (src/state/theme.ts). A file of its own because the page's policy allows no inline scripts.
(function () {
  var query = new URLSearchParams(location.search), theme = null;
  try { theme = localStorage.getItem("locus:theme"); } catch (e) { /* storage can be blocked */ }
  if (query.has("embed") && /^(light|dark)$/.test(query.get("theme") || "")) theme = query.get("theme");
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
})();
