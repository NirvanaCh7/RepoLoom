(() => {
  try {
    const stored = localStorage.getItem('repoloom.theme');
    const mode = stored === 'light' || stored === 'dark' || stored === 'system' ? stored : 'system';
    const dark = mode === 'dark' || (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
    const theme = dark ? 'dark' : 'light';
    document.documentElement.dataset.theme = theme;
    document.documentElement.style.colorScheme = theme;
    document.documentElement.style.backgroundColor = dark ? '#0a0c0f' : '#f3f4f6';
  } catch {
    // localStorage or matchMedia may be unavailable; CSS defaults still apply.
  }
})();
