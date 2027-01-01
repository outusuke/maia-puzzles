let txOpening = "";
{
  const input = document.getElementById("tacticsOpening");
  const list = document.getElementById("tacticsOpenings");
  const clear = document.getElementById("tacticsOpeningClear");
  let all = null, shown = [], active = -1, source = "";

  const close = () => {
    list.hidden = true;
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
    active = -1;
  };

  window.txSetOpening = (name) => {
    txOpening = input.value = name;
    clear.hidden = !name;
    close();
  };

  const message = (text) => {
    list.replaceChildren(Object.assign(document.createElement("li"), { textContent: text }));
  };

  const render = () => {
    const query = input.value === txOpening ? "" : input.value.trim().toLowerCase();
    shown = all.filter(([name]) => name.toLowerCase().includes(query));
    active = -1;
    input.removeAttribute("aria-activedescendant");
    if (!shown.length) return message(all.length ? "No matching opening" : "This file has no opening tags");
    list.replaceChildren(...shown.map(([name, count], i) => {
      const item = Object.assign(document.createElement("li"), { id: `opening${i}`, textContent: name });
      item.setAttribute("role", "option");
      item.append(Object.assign(document.createElement("span"), { textContent: count.toLocaleString() }));
      item.addEventListener("click", () => txSetOpening(name));
      return item;
    }));
  };

  const open = async () => {
    list.hidden = false;
    input.setAttribute("aria-expanded", "true");
    if (!txPath) return message("Choose a puzzle file first");
    const key = JSON.stringify([txPath, packFilters()]);
    if (source !== key) {
      message("Loading openings…");
      try {
        all = await invoke("list_openings", { path: txPath, filters: packFilters() });
        source = key;
      } catch (err) {
        return message(String(err));
      }
    }
    render();
    list.scrollIntoView({ block: "nearest" });
  };

  const move = (step) => {
    if (!shown.length) return;
    active = active < 0 && step < 0 ? shown.length - 1 : (active + step + shown.length) % shown.length;
    [...list.children].forEach((item, i) => item.setAttribute("aria-selected", String(i === active)));
    input.setAttribute("aria-activedescendant", `opening${active}`);
    list.children[active].scrollIntoView({ block: "nearest" });
  };

  input.addEventListener("focus", () => { input.select(); open(); });
  input.addEventListener("click", () => { if (list.hidden) open(); });
  input.addEventListener("input", () => { clear.hidden = !input.value; open(); });
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (list.hidden) open();
      else move(e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Enter" && !list.hidden) {
      e.preventDefault();
      const pick = shown[active] || (shown.length === 1 && shown[0]);
      if (pick) txSetOpening(pick[0]);
    } else if (e.key === "Escape") {
      txSetOpening(list.hidden ? "" : txOpening);
    }
  });
  // keeps focus on the input while the list is clicked or scrolled
  list.addEventListener("mousedown", (e) => e.preventDefault());
  input.addEventListener("blur", () => txSetOpening(input.value.trim() ? txOpening : ""));
  clear.addEventListener("click", () => txSetOpening(""));
}
