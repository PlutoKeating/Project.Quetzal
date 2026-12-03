// Runs before CSS and hydration, including on a direct visit to a document.
(() => {
  const key = 'gleanit.theme';
  const root = document.documentElement;
  function save(theme) {
    try { localStorage.setItem(key, theme); } catch { /* Storage disabled: keep this page's choice. */ }
  }
  function apply(value) {
    const light = value === 'light' || value === 'morning';
    root.dataset.theme = light ? 'light' : 'dark';
    document.querySelector('.site-theme')?.setAttribute('aria-pressed', String(light));
    if (value === 'morning') save('light');
  }
  let stored;
  try { stored = localStorage.getItem(key); } catch { /* Use dark on first paint. */ }
  apply(stored);
  document.addEventListener('DOMContentLoaded', () => apply(root.dataset.theme), { once: true });
  document.addEventListener('mousedown', event => {
    if (event.target.closest?.('.site-theme')) event.preventDefault(); // Keep the reader's focus and selection.
  });
  document.addEventListener('click', event => {
    if (!event.target.closest?.('.site-theme')) return;
    apply(root.dataset.theme === 'dark' ? 'light' : 'dark');
    save(root.dataset.theme);
  });
  addEventListener('storage', event => {
    if (event.key === key || event.key === null) apply(event.newValue);
  });
})();
