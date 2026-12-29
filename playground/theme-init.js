// Synchronous color-scheme bootstrapper (prevents light/dark FOUC without inline scripts).
try {
  const saved = localStorage.getItem('specdraw-color-scheme');
  const meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) {
    meta.content = saved === 'light' || saved === 'dark' ? saved : 'light dark';
  }
} catch {}
