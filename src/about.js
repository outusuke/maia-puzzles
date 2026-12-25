const aboutOverlay = document.getElementById("about-overlay");
const aboutClose = document.getElementById("about-close");
const aboutVersion = document.getElementById("about-version");
const destinationsPref = document.getElementById("pref-destinations");
const DESTINATIONS_KEY = "maia3.showDestinations";
let aboutOpener = null;

try { destinationsPref.checked = localStorage.getItem(DESTINATIONS_KEY) !== "0"; } catch {}
document.documentElement.classList.toggle("noDestinations", !destinationsPref.checked);
destinationsPref.addEventListener("change", () => {
  document.documentElement.classList.toggle("noDestinations", !destinationsPref.checked);
  try { localStorage.setItem(DESTINATIONS_KEY, destinationsPref.checked ? "1" : "0"); } catch {}
});

const PACK_KEY = "puzzleFilters";
const packSelects = {
  popularity: document.getElementById("packPopularity"),
  plays: document.getElementById("packPlays"),
  per_band: document.getElementById("packPerBand"),
};
const packFilters = () => Object.fromEntries(
  Object.entries(packSelects).map(([name, el]) => [name, Number(el.value)]));
try {
  const saved = JSON.parse(localStorage.getItem(PACK_KEY));
  for (const [name, el] of Object.entries(packSelects)) {
    if (saved?.[name] !== undefined) el.value = saved[name];
  }
} catch {}
for (const el of Object.values(packSelects)) {
  el.addEventListener("change", () => {
    try { localStorage.setItem(PACK_KEY, JSON.stringify(packFilters())); } catch {}
  });
}

const themeSelect = document.getElementById("theme-select");

function showTheme() {
  const current = window.maiaTheme.get();
  for (const btn of themeSelect.querySelectorAll("button")) {
    const on = btn.dataset.value === current;
    btn.classList.toggle("active", on);
    btn.setAttribute("aria-checked", String(on));
  }
}

themeSelect.addEventListener("click", (e) => {
  const btn = e.target.closest("button[data-value]");
  if (!btn) return;
  window.maiaTheme.set(btn.dataset.value);
  showTheme();
});
showTheme();

async function loadAboutVersion() {
  try { aboutVersion.textContent = `Version ${await window.__TAURI__.core.invoke("app_version")}`; } catch {}
}

function openAbout() {
  aboutOpener = document.activeElement;
  aboutOverlay.classList.add("show");
  aboutOverlay.querySelector(".aboutCard").scrollTop = 0;
  aboutClose.focus({ preventScroll: true });
}

function closeAbout() {
  aboutOverlay.classList.remove("show");
  if (aboutOpener) aboutOpener.focus();
}

document.querySelector(".aboutOpen").addEventListener("click", openAbout);
aboutClose.addEventListener("click", closeAbout);
aboutOverlay.addEventListener("click", (e) => { if (e.target === aboutOverlay) closeAbout(); });

document.addEventListener("keydown", (e) => {
  if (!aboutOverlay.classList.contains("show")) return;
  if (e.key === "Escape") closeAbout();
  if (e.key === "Tab") {
    const items = [...aboutOverlay.querySelectorAll("a[href], button, input, select, textarea")]
      .filter((el) => !el.disabled && el.offsetParent !== null);
    const first = items[0], last = items[items.length - 1];
    if (first && e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (first && !e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  }
});

loadAboutVersion();

const PREFS_KEY = "maia3.reviewPrefs";
const sfThreads = document.getElementById("sfThreads");
const sfHash = document.getElementById("sfHash");
const maxThreads = Math.max(1, navigator.hardwareConcurrency || 1);
sfThreads.innerHTML = `<option value="">Auto (half the cores)</option>` +
  Array.from({ length: maxThreads }, (_, i) => `<option value="${i + 1}">${i + 1}</option>`).join("");
const pushStockfishOptions = () => {
  invoke("set_stockfish_options", {
    threads: sfThreads.value ? Number(sfThreads.value) : null,
    hashMb: sfHash.value ? Number(sfHash.value) : null,
  }).catch(() => {});
};

function savePrefs() {
  try {
    localStorage.setItem(PREFS_KEY, JSON.stringify({
      threads: sfThreads.value, hash: sfHash.value, hiRating: document.getElementById("tacticsRating").value,
    }));
  } catch {}
}

let prefs = null;
try { prefs = JSON.parse(localStorage.getItem(PREFS_KEY)); } catch {}
if (prefs?.threads && Number(prefs.threads) <= maxThreads) sfThreads.value = prefs.threads;
if (prefs?.hash) sfHash.value = prefs.hash;
if (sfThreads.value || sfHash.value) pushStockfishOptions();
for (const el of [sfThreads, sfHash]) el.addEventListener("change", () => { pushStockfishOptions(); savePrefs(); });
