{
  const KEYS = ["puzzleScore", "puzzleEngines", "puzzleAuto", "puzzleLevel", "puzzleFilters",
    "maia3.showDestinations", "maia3.reviewPrefs", "maia3.theme"];
  const status = document.getElementById("backupStatus");
  const choices = document.getElementById("backupChoices");
  let incoming = null;

  const read = (text) => {
    const file = JSON.parse(text);
    const score = JSON.parse(file.data.puzzleScore);
    if (file.app !== "maia-puzzles" || !Number.isFinite(score.r) || !Array.isArray(score.seen)) throw new Error();
    return file.data;
  };

  // the rating can't be averaged, so it comes from whichever side has solved more
  const merge = (mine, theirs) => {
    const more = theirs.seen.length > (mine.seen?.length || 0) ? theirs : mine;
    const perf = { ...mine.perf };
    for (const [theme, entry] of Object.entries(theirs.perf || {})) {
      if (!perf[theme] || entry[1] > perf[theme][1]) perf[theme] = entry;
    }
    return { ...more, perf, seen: [...new Set([...(mine.seen || []), ...theirs.seen])].slice(-5000) };
  };

  const apply = (replace) => {
    try {
      if (replace) {
        for (const key of KEYS) {
          if (typeof incoming[key] === "string") localStorage.setItem(key, incoming[key]);
          else localStorage.removeItem(key);
        }
      } else {
        localStorage.setItem("puzzleScore", JSON.stringify(merge(txScore, JSON.parse(incoming.puzzleScore))));
      }
      location.reload();
    } catch (err) {
      status.textContent = `Couldn't import: ${err}`;
    }
  };

  const solved = (score) => `rating ${Math.round(score.r)}, ${score.seen.length.toLocaleString()} puzzles`;

  document.getElementById("backupExport").addEventListener("click", async () => {
    const data = Object.fromEntries(KEYS.map((key) => [key, localStorage.getItem(key)]).filter(([, value]) => value !== null));
    data.puzzleScore ??= JSON.stringify(txScore);
    try {
      const saved = await invoke("save_backup", { data: JSON.stringify({ app: "maia-puzzles", version: 1, data }) });
      if (saved) status.textContent = "Backup saved.";
    } catch (err) {
      status.textContent = String(err);
    }
  });

  document.getElementById("backupImport").addEventListener("click", async () => {
    choices.hidden = true;
    try {
      const text = await invoke("open_backup");
      if (text === null) return;
      incoming = read(text);
    } catch {
      status.textContent = "That file isn't a maia puzzles backup.";
      return;
    }
    status.textContent = `Backup: ${solved(JSON.parse(incoming.puzzleScore))}. Here now: ${solved(txScore)}.`;
    choices.hidden = false;
  });

  document.getElementById("backupMerge").addEventListener("click", () => apply(false));
  document.getElementById("backupReplace").addEventListener("click", () => apply(true));
  document.getElementById("backupCancel").addEventListener("click", () => {
    choices.hidden = true;
    status.textContent = "";
  });
}
