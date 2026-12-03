// Runs before CSS and the application bundle, including on a direct deep link.
(() => {
  const key = "gleanit.theme";
  const root = document.documentElement;
  const sun = "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5";
  const moon = "M20.5 14.3A9 9 0 0 1 9.7 3.5a9 9 0 1 0 10.8 10.8Z";

  function save(theme) {
    try { localStorage.setItem(key, theme); } catch { /* Storage disabled: keep this page's choice. */ }
  }

  function apply(value) {
    const light = value === "light" || value === "morning";
    root.dataset.theme = light ? "light" : "dark";
    const button = document.querySelector("button[data-gleanit-theme]");
    button?.setAttribute("aria-pressed", String(light));
    button?.querySelector('[data-role="theme-glyph"]')?.setAttribute("d", light ? moon : sun);
    if (value === "morning") save("light");
  }

  let stored;
  try { stored = localStorage.getItem(key); } catch { /* Use dark on first paint. */ }
  apply(stored);
  document.addEventListener("DOMContentLoaded", () => apply(root.dataset.theme), { once: true });
  document.addEventListener("click", (event) => {
    if (!(event.target instanceof Element) || !event.target.closest("button[data-gleanit-theme]")) return;
    apply(root.dataset.theme === "dark" ? "light" : "dark");
    save(root.dataset.theme);
  });
  addEventListener("storage", (event) => {
    if (event.key === key || event.key === null) apply(event.newValue);
  });
})();
