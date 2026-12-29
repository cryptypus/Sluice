// Runs before the first paint, so the window never flashes in the wrong theme.
(function () {
  var stored = {};
  try {
    stored = JSON.parse(localStorage.getItem("prefs") || "{}");
  } catch (_) {}
  var root = document.documentElement;
  var dark = matchMedia("(prefers-color-scheme: dark)").matches;
  root.dataset.theme = !stored.theme || stored.theme === "system" ? (dark ? "dark" : "light") : stored.theme;
  root.dataset.density = stored.density || "normal";
})();
