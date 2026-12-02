// Shared synchronous head script. No remote resources, cookies or OS preference.
(() => {
  const key = 'gleanit.theme';
  function apply(value) {
    const morning = value === 'morning';
    document.documentElement.dataset.theme = morning ? 'morning' : 'dark';
    for (const input of document.querySelectorAll('input[data-gleanit-morning]')) input.checked = morning;
  }
  let saved;
  try { saved = localStorage.getItem(key); } catch { /* Storage can be blocked. */ }
  apply(saved);
  document.addEventListener('DOMContentLoaded', () => apply(document.documentElement.dataset.theme), { once: true });
  document.addEventListener('change', ({ target }) => {
    if (!(target instanceof HTMLInputElement) || !target.hasAttribute('data-gleanit-morning')) return;
    const theme = target.checked ? 'morning' : 'dark';
    apply(theme);
    try { localStorage.setItem(key, theme); } catch { /* Keep the live selection. */ }
  });
  addEventListener('storage', event => {
    if (event.key === key || event.key === null) apply(event.newValue);
  });
})();
