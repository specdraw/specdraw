// Preserve backward compatibility for legacy root `#v=1&...` Playground share links.
(function redirectLegacyShareHash() {
  function check() {
    try {
      const hash = window.location.hash || '';
      if (hash.startsWith('#v=1&')) {
        window.location.replace('./playground/' + hash);
      }
    } catch {}
  }
  check();
  window.addEventListener('hashchange', check);
})();
