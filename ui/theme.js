/* Apply the saved theme before the first paint. Dark is the default. */
(() => {
  const stored = (() => {
    try {
      return localStorage.getItem("unki-theme");
    } catch {
      return null;
    }
  })();
  document.documentElement.dataset.theme = stored === "light" ? "light" : "dark";
})();
