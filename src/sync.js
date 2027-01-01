{
  const input = document.getElementById("syncDir");
  const status = document.getElementById("syncStatus");
  const choose = document.getElementById("syncChoose");
  const android = /Android/i.test(navigator.userAgent);
  let device = localStorage.getItem("syncDevice");
  if (!device) {
    device = Math.random().toString(36).slice(2, 10);
    localStorage.setItem("syncDevice", device);
  }
  input.value = localStorage.getItem("syncDir") || "";
  document.getElementById("syncDesktop").hidden = android;
  document.getElementById("syncPhone").hidden = !android;
  input.readOnly = android;
  choose.hidden = android;

  // the most recently played side carries the rating; solved puzzles and themes are combined
  const merge = (mine, theirs) => {
    const newer = (theirs.at || 0) - (mine.at || 0) || theirs.seen.length - (mine.seen?.length || 0);
    const perf = { ...mine.perf };
    for (const [theme, entry] of Object.entries(theirs.perf || {})) {
      if (!perf[theme] || entry[1] > perf[theme][1]) perf[theme] = entry;
    }
    const seen = [...new Set([...(mine.seen || []), ...theirs.seen])].slice(-5000);
    return { ...mine, ...(newer > 0 ? theirs : {}), perf, seen };
  };

  let queue = Promise.resolve();
  const run = async () => {
    const dir = input.value.trim();
    if (!dir) return;
    try {
      for (const text of await invoke("sync_read", { dir, device })) {
        try {
          const score = JSON.parse(text);
          if (Number.isFinite(score.r) && Array.isArray(score.seen)) Object.assign(txScore, merge(txScore, score));
        } catch {}
      }
      localStorage.setItem("puzzleScore", JSON.stringify(txScore));
      await invoke("sync_write", { dir, device, data: JSON.stringify(txScore) });
      txShowGraph();
      status.textContent = `Synced at ${new Date().toLocaleTimeString()}.`;
    } catch (err) {
      status.textContent = String(err);
    }
  };
  window.txSync = () => (queue = queue.then(run));

  input.addEventListener("change", () => {
    localStorage.setItem("syncDir", input.value.trim());
    status.textContent = "";
    txSync();
  });
  choose.addEventListener("click", async () => {
    const dir = await invoke("pick_sync_folder");
    if (!dir) return;
    input.value = dir;
    input.dispatchEvent(new Event("change"));
  });
  document.addEventListener("visibilitychange", () => txSync());
  window.addEventListener("focus", () => txSync());
  // the phone's folder is fixed, so there is nothing to choose
  if (android) invoke("pick_sync_folder").then((dir) => { input.value = dir; txSync(); });
  else txSync();
}
