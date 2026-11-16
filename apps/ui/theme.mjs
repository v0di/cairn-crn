// Appearance contains no wallet data. Load before CSS to avoid a light flash.
const key = 'cairn-appearance';
const valid = (value) => ['system', 'light', 'dark'].includes(value);
const system = window.matchMedia('(prefers-color-scheme: dark)');
let preference = 'system';
try {
  const saved = window.localStorage.getItem(key);
  if (valid(saved)) {
    preference = saved;
  }
} catch {
  // Restricted storage still permits a session-only appearance choice.
}
function apply() {
  const dark = preference === 'dark' || (preference === 'system' && system.matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) {
    meta.content = dark ? '#14131d' : '#f7f8fb';
  }
  window.dispatchEvent(new Event('cairn-appearance-change'));
}
window.cairnAppearance = Object.freeze({
  get preference() {
    return preference;
  },
  setPreference(value) {
    if (!valid(value)) {
      throw new Error('Choose System, Light or Dark appearance.');
    }
    preference = value;
    let saved = true;
    try {
      window.localStorage.setItem(key, preference);
    } catch {
      saved = false;
    }
    apply();
    return saved;
  },
});
system.addEventListener('change', () => {
  if (preference === 'system') {
    apply();
  }
});
window.addEventListener('storage', (event) => {
  if (event.key === key || event.key === null) {
    preference = valid(event.newValue) ? event.newValue : 'system';
    apply();
  }
});
apply();
