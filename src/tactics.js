const tx = Object.fromEntries(
  ["Board", "Promo", "Form", "Pick", "Min", "Max", "Theme", "Status", "Hint", "Solve", "Next",
    "Back", "Fwd", "Redo", "Auto", "Sf", "SfOut", "Maia", "MaiaOut", "Rating", "Level", "Custom", "Range"]
    .map((n) => [n.toLowerCase(), document.getElementById("tactics" + n)]));
const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
let txList = [], txIndex = 0, txStep = 0, txFen = START_FEN, txLast = null;
let txSelected = null, txTargets = [], txFlip = false, txBusy = true;
let txPlayed = [], txShown = null, txArrows = { sf: [], maia: [] };

let txPath = "";
let txWrong = null, txMiss = null;
// txFree unlocks the board once a puzzle is over; txLine is what the arrows step through
let txFree = false, txLine = null, txBranched = false, txDoneStatus = [];
let txWant = {};
try { txWant = JSON.parse(localStorage.getItem("puzzleEngines")) || {}; } catch {}

for (let r = 600; r <= 2600; r += 100) tx.rating.add(new Option(`Maia ${r}`, r));
tx.rating.value = prefs?.hiRating || "1500";
tx.rating.addEventListener("change", savePrefs);

function hiPct(p) { return `${(p * 100).toFixed(p < 0.1 ? 1 : 0)}%`; }

function hiArrowsFrom(moves) {
  if (!moves) return [];
  return moves.moves.slice(0, 2).map((m) => {
    const sq = uciToSquares(m.uci);
    return sq ? { from: sq[0], to: sq[1], brush: "human", opacity: 0.5 + 0.4 * m.prob } : null;
  }).filter(Boolean);
}

function formatEngineEval(line) {
  if (line.mate !== null && line.mate !== undefined) return line.mate === 0 ? "#" : `#${line.mate}`;
  const pawns = (line.scoreCp || 0) / 100;
  return (pawns > 0 ? "+" : "") + pawns.toFixed(2);
}

let txModel = null;
async function txModelId() {
  txModel ||= (await invoke("list_models"))[0];
  if (!txModel) throw new Error("This build has no Maia-3 model bundled.");
  return txModel;
}

let txScore = { r: 1500, rd: 500, vol: 0.09, seen: [] };
try { txScore = JSON.parse(localStorage.getItem("puzzleScore")) || txScore; } catch {}
let txRedo = false, txResolved = false;
txScore.missed ||= [];
txScore.history ||= [];
txScore.perf ||= {};
delete txScore.themes;
// these describe length or source rather than a skill to train
const SKIP_THEMES = ["oneMove", "short", "long", "veryLong", "crushing", "advantage", "equality",
  "master", "masterVsMaster", "superGM"];
const MIN_TRIES = 5;

function txCountThemes(themes = [], won, rating) {
  for (const name of themes.filter((t) => !SKIP_THEMES.includes(t) && !/^mateIn/.test(t))) {
    const [solved, tries, ratings] = txScore.perf[name] || [0, 0, 0];
    txScore.perf[name] = [solved + (won ? 1 : 0), tries + 1, ratings + rating];
  }
}

// Lichess dashboard formula
function txPerformance([solved, tries, ratings]) {
  return Math.round(ratings / tries - 500 + 1000 * solved / tries);
}

function txTrain(name, label) {
  if (![...tx.theme.options].some((o) => o.value === name)) tx.theme.add(new Option(label, name));
  tx.theme.value = name;
  tx.form.requestSubmit(tx.form.querySelector('button[type="submit"]'));
}

const txThemeLabel = (name) => name.replace(/([a-z])([A-Z0-9])/g, "$1 $2").toLowerCase();

function txThemeButton([name, stats]) {
  const label = txThemeLabel(name);
  const button = document.createElement("button");
  button.type = "button";
  button.className = "small";
  button.textContent = `${label} ${txPerformance(stats)} (${stats[0]}/${stats[1]})`;
  button.addEventListener("click", () => txTrain(name, label));
  return button;
}

// pulled toward zero so a handful of tries can't top the list
function txGap(stats, overall) {
  return (txPerformance(stats) - overall) * stats[1] / (stats[1] + 10);
}

// bars grow from the middle, which is your overall performance
function txThemeRow([name, stats], overall, widest) {
  const label = txThemeLabel(name), gap = txGap(stats, overall), weak = txPerformance(stats) < overall;
  const row = document.createElement("button");
  row.type = "button";
  row.className = "themeRow";
  row.title = `performance ${txPerformance(stats)}, solved ${stats[0]} of ${stats[1]}`;
  const [text, track, value] = [0, 1, 2].map(() => document.createElement("span"));
  text.textContent = label;
  track.className = "themeTrack";
  const bar = document.createElement("i");
  bar.className = weak ? "weak" : "strong";
  bar.style.width = `${Math.abs(gap) / widest * 50}%`;
  track.append(bar);
  value.textContent = `${weak ? "−" : "+"}${Math.round(Math.abs(gap))} (${stats[0]}/${stats[1]})`;
  row.append(text, track, value);
  row.addEventListener("click", () => {
    txShowTab("puzzles");
    txTrain(name, label);
  });
  return row;
}

function txThemeSummary() {
  // Lichess gives every puzzle exactly one phase, so the three add up to the overall total
  const total = ["opening", "middlegame", "endgame"]
    .map((phase) => txScore.perf[phase] || [0, 0, 0])
    .reduce((sum, stats) => sum.map((v, i) => v + stats[i]));
  const overall = txPerformance(total);
  const ranked = Object.entries(txScore.perf)
    .filter(([, [, tries]]) => tries >= MIN_TRIES)
    .sort(([, a], [, b]) => txGap(a, overall) - txGap(b, overall));
  const weak = ranked.filter(([, stats]) => stats[1] - stats[0] >= 3 && txPerformance(stats) < overall);
  const strong = ranked.filter(([, stats]) => stats[0] >= 3 && txPerformance(stats) > overall).reverse();
  return { total, overall, weak, strong };
}

function txShowWeak() {
  const weak = txThemeSummary().weak.slice(0, 3);
  document.getElementById("tacticsWeak")
    .replaceChildren(...(weak.length ? ["Weakest themes: "] : []), ...weak.map(txThemeButton));
}

const dash = Object.fromEntries(["played", "solved", "performance", "readout", "chart", "themes"]
  .map((n) => [n, document.getElementById("dash-" + n)]));

function txDrawRating() {
  const points = txScore.history, last = points.length - 1;
  if (last < 1) {
    dash.readout.textContent = "Solve a puzzle to start your rating graph.";
    return dash.chart.replaceChildren();
  }
  const width = dash.chart.clientWidth, height = 200, left = 40, edge = 8;
  const low = Math.floor(Math.min(...points) / 100) * 100;
  const high = Math.max(low + 100, Math.ceil(Math.max(...points) / 100) * 100);
  const x = (i) => left + i / last * (width - left - edge);
  const y = (rating) => height - edge - (rating - low) / (high - low) * (height - 2 * edge);
  const step = Math.ceil((high - low) / 400) * 100;
  let grid = "";
  for (let rating = low; rating <= high; rating += step) {
    grid += `<line x1="${left}" x2="${width - edge}" y1="${y(rating)}" y2="${y(rating)}" stroke="var(--border)" />` +
      `<text x="0" y="${y(rating) + 4}" fill="var(--muted)" font-size="11">${rating}</text>`;
  }
  dash.chart.innerHTML = `<svg width="${width}" height="${height}" role="img" style="display:block;touch-action:pan-y">${grid}` +
    `<polyline points="${points.map((r, i) => `${x(i)},${y(r)}`).join(" ")}" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linejoin="round" />` +
    `<circle r="4" fill="var(--accent)" stroke="var(--panel-bg)" stroke-width="2" /></svg>`;
  const svg = dash.chart.firstChild, dot = svg.querySelector("circle");
  svg.setAttribute("aria-label", `rating history, from ${points[0]} to ${points[last]}`);
  const mark = (i) => {
    dot.setAttribute("cx", x(i));
    dot.setAttribute("cy", y(points[i]));
    dash.readout.textContent = i === last
      ? `${points[i]} now, over your last ${last} rated puzzles`
      : `${points[i]}, ${last - i} puzzles ago`;
  };
  svg.addEventListener("pointermove", (e) => {
    const at = (e.clientX - svg.getBoundingClientRect().left - left) / (width - left - edge);
    mark(Math.round(Math.min(1, Math.max(0, at)) * last));
  });
  svg.addEventListener("pointerleave", () => mark(last));
  mark(last);
}

window.addEventListener("resize", () => {
  if (document.body.dataset.tab === "dashboard") txDrawRating();
});

function txShowDashboard() {
  const { total: [solved, tries], overall, weak, strong } = txThemeSummary();
  dash.played.textContent = tries;
  dash.solved.textContent = tries ? `${Math.round(solved / tries * 100)}%` : "–";
  dash.performance.textContent = tries ? overall : "–";
  const themes = weak.concat(strong.slice().reverse());
  const widest = Math.max(...themes.map(([, stats]) => Math.abs(txGap(stats, overall))));
  dash.themes.replaceChildren(...(themes.length
    ? themes.map((theme) => txThemeRow(theme, overall, widest))
    : [`Themes show up after ${MIN_TRIES} rated tries of the same one.`]));
  txDrawRating();
}

function txShowTab(name) {
  document.body.dataset.tab = name;
  for (const panel of document.querySelectorAll(".tabPanel")) {
    panel.classList.toggle("active", panel.id === name + "Tab");
  }
  for (const button of document.querySelectorAll(".tabs button")) {
    if (button.dataset.tab === name) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  // drawn once visible, so the graph can measure its width
  if (name === "dashboard") txShowDashboard();
}

document.querySelector(".tabs").addEventListener("click", (e) => {
  const button = e.target.closest("button[data-tab]");
  if (button) txShowTab(button.dataset.tab);
});

const REDO_DELAY = 24 * 60 * 60 * 1000;

function txDue() {
  return txScore.missed.filter((m) => m.due <= Date.now());
}

function txShowRedo() {
  const due = txDue().length;
  tx.redo.textContent = `Redo missed (${due})`;
  tx.redo.disabled = due === 0;
}

function txSaveScore() {
  try { localStorage.setItem("puzzleScore", JSON.stringify(txScore)); } catch {}
  txShowRedo();
}

function txSchedule(puzzle, solved) {
  txScore.missed = txScore.missed.filter((m) => m.puzzle.id !== puzzle.id);
  if (!solved) txScore.missed = txScore.missed.concat({ puzzle, due: Date.now() + REDO_DELAY }).slice(-500);
  txSaveScore();
}

function txShowGraph() {
  const points = txScore.history.slice(-100);
  const graph = document.getElementById("tacticsGraph");
  graph.style.display = points.length < 2 ? "none" : "";
  if (points.length < 2) return;
  const low = Math.min(...points), span = Math.max(100, Math.max(...points) - low);
  graph.querySelector("polyline").setAttribute("points", points
    .map((r, i) => `${(i / (points.length - 1) * 100).toFixed(2)},${(29 - (r - low) / span * 28).toFixed(2)}`)
    .join(" "));
  graph.setAttribute("aria-label", `rating history, ${points[0]} to ${points.at(-1)}`);
}
txShowGraph();

// 300 point steps, as in Lichess's difficulty setting
function txBounds() {
  if (tx.level.value === "custom") return [Number(tx.min.value), Number(tx.max.value)];
  const middle = Math.round(txScore.r) + Number(tx.level.value);
  return [middle - 150, middle + 150];
}

function txShowRange() {
  const custom = tx.level.value === "custom";
  tx.custom.style.display = custom ? "" : "none";
  tx.range.textContent = custom ? "" : `Loads puzzles rated ${txBounds().join(" to ")}.`;
}

try { tx.level.value = localStorage.getItem("puzzleLevel") ?? "0"; } catch {}
tx.level.addEventListener("change", () => {
  try { localStorage.setItem("puzzleLevel", tx.level.value); } catch {}
  txShowRange();
});

function txShowScore(change) {
  txShowRange();
  const sign = change > 0 ? "+" : "";
  document.getElementById("tacticsScore").textContent =
    `Your rating: ${Math.round(txScore.r)}` +
    (change === undefined ? "" : ` (${sign}${change})`) +
    (txScore.rd > 110 ? " · still settling" : "");
}
txShowScore();

// only the first try is rated
function txRate(won) {
  if (txResolved) return;
  txResolved = true;
  const puzzle = txList[txIndex], { id, rating } = puzzle;
  if (txRedo) return txSchedule(puzzle, won);
  if (txScore.seen.includes(id)) return;
  const before = Math.round(txScore.r);
  if (!txScore.history.length) txScore.history.push(before);
  Object.assign(txScore, glicko(txScore, rating, won ? 1 : 0));
  txScore.history = txScore.history.concat(Math.round(txScore.r)).slice(-500);
  txCountThemes(puzzle.themes, won, rating);
  txScore.seen = txScore.seen.concat(id).slice(-5000);
  if (won) txSaveScore();
  else txSchedule(puzzle, false);
  txShowGraph();
  txShowWeak();
  txShowScore(Math.round(txScore.r) - before);
}

function txSetPath(path) {
  txPath = path;
  tx.pick.textContent = path.split(/[\\/]/).pop() || "Choose file";
  tx.pick.title = path;
}

try { txSetPath(localStorage.getItem("puzzlePath") || ""); } catch {}

function txRender() {
  const key = [txFen, tx.sf.checked, tx.maia.checked, tx.rating.value].join("|");
  if (key !== txShown) txAnalyse(key);
  renderChessBoard(tx.board, txFen, {
    interactive: !txBusy || txFree,
    flipped: txFlip,
    lastMove: txLast,
    selected: txSelected,
    legalTargets: txTargets,
    arrows: txArrows.sf.concat(txArrows.maia, txFen === txMiss?.after ? txMiss.arrows : []),
    canDrag: (piece) => (!txBusy || txFree) && isPieceOfColor(piece, sideToMove(txFen)),
    onGrab: txClick,
    onSquareClick: txClick,
    onDeselect: () => { txClearSelection(); txRender(); },
    onDropMove: (from, to) => {
      if (txSelected === from && txTargets.length && !txTargets.includes(to)) return txRender();
      txClearSelection();
      txAttempt(from, to);
    },
  });
  tx.board.querySelector(`.square[data-square="${txWrong}"]`)?.classList.add("wrong");
}

// misses saved by older builds have no setup move
function txHistory(puzzle, ucis) {
  if (!puzzle) return [START_FEN, ucis];
  return puzzle.setup ? [puzzle.start, [puzzle.setup, ...ucis]] : [puzzle.fen, ucis];
}

function txAnalyse(key) {
  txShown = key;
  txArrows = { sf: [], maia: [] };
  tx.sfout.textContent = tx.sf.checked ? "Thinking…" : "";
  tx.maiaout.textContent = tx.maia.checked ? "Thinking…" : "";
  const fen = txFen, [startFen, ucis] = txHistory(txList[txIndex], txPlayed.slice());
  const stale = () => key !== txShown;
  if (tx.sf.checked) txRunStockfish(fen, stale);
  if (tx.maia.checked) txRunMaia(startFen, ucis, stale);
}

function txEngineRow(name, ...cells) {
  const row = document.createElement("div");
  row.className = name;
  row.append(...cells.map(([tag, text]) => Object.assign(document.createElement(tag), { textContent: text })));
  return row;
}

// the engines answer one request at a time, so only the newest position is kept waiting
function txLatestOnly(run) {
  let busy = false, next = null;
  return async (...args) => {
    next = args;
    if (busy) return;
    busy = true;
    while (next) {
      const latest = next;
      next = null;
      await run(...latest).catch((err) => console.error(err));
    }
    busy = false;
  };
}

const txRunStockfish = txLatestOnly(txStockfish);
const txRunMaia = txLatestOnly(txMaia);

async function txStockfish(fen, stale) {
  try {
    const lines = await invoke("engine_lines", { fen, depth: 14, multipv: 3 });
    if (stale()) return;
    tx.sfout.textContent = lines.length ? "" : "No moves to analyze.";
    for (const line of lines) {
      tx.sfout.append(txEngineRow("sfRow", ["b", formatEngineEval(line)], ["span", line.sans.slice(0, 6).join(" ")]));
    }
    const best = lines[0]?.ucis.length && uciToSquares(lines[0].ucis[0]);
    txArrows.sf = best ? [{ from: best[0], to: best[1], brush: "blue" }] : [];
    txRender();
  } catch (err) {
    if (!stale()) tx.sfout.textContent = String(err);
  }
}

async function txMaia(startFen, ucis, stale) {
  try {
    await invoke("start_insights_engine", { command: await txModelId() });
    const rating = Number(tx.rating.value);
    const data = await invoke("human_moves", { startFen, ucis, played: null, ratings: [rating], rating });
    if (stale()) return;
    tx.maiaout.textContent = data.moves.length ? "" : "No moves to analyze.";
    for (const m of data.moves.slice(0, 4)) {
      const row = txEngineRow("maiaRow", ["b", m.san], ["i", ""], ["span", hiPct(m.prob)]);
      row.style.setProperty("--p", m.prob);
      tx.maiaout.append(row);
    }
    txArrows.maia = hiArrowsFrom(data);
    txRender();
  } catch (err) {
    if (!stale()) tx.maiaout.textContent = "Maia isn't available: " + err;
  }
}

function txSeek(count) {
  const puzzle = txList[txIndex];
  const line = txLine || puzzle;
  count = Math.max(0, Math.min(count, line.ucis.length));
  txPlayed = line.ucis.slice(0, count);
  txFen = count ? line.fens[count - 1] : puzzle.fen;
  const last = count ? line.ucis[count - 1] : puzzle.setup;
  txLast = last ? uciToSquares(last) : null;
  tx.back.disabled = count === 0;
  tx.fwd.disabled = count === line.ucis.length;
  txClearSelection();
  txRender();
}

function txFold(folded) {
  tx.form.classList.toggle("folded", folded);
  document.getElementById("tacticsFold").setAttribute("aria-expanded", String(!folded));
}

document.getElementById("tacticsFold").addEventListener("click", () => txFold(!tx.form.classList.contains("folded")));

const KEYS = { ArrowLeft: tx.back, ArrowRight: tx.fwd, h: tx.hint, n: tx.next };
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey || e.target.closest("input, select")) return;
  if (document.body.dataset.tab !== "puzzles" || aboutOverlay.classList.contains("show")) return;
  const button = KEYS[e.key.length > 1 ? e.key : e.key.toLowerCase()];
  if (!button) return;
  e.preventDefault();
  button.click();
});

function txSay(text, mood = "") {
  tx.status.textContent = text;
  tx.status.dataset.mood = mood;
}

function txClearSelection() { txSelected = txWrong = null; txTargets = []; }

async function txClick(sq) {
  if (txBusy && !txFree) return;
  if (txSelected && txTargets.includes(sq)) {
    const from = txSelected;
    txClearSelection();
    return txAttempt(from, sq);
  }
  const piece = fenToBoard(txFen)[sq];
  if (!piece || !isPieceOfColor(piece, sideToMove(txFen))) {
    txClearSelection();
    return txRender();
  }
  if (txSelected === sq) return;
  txSelected = sq;
  txTargets = [];
  txRender();
  const fen = txFen;
  const targets = await invoke("scratch_legal_targets", { fen, square: sq }).catch(() => []);
  if (txSelected !== sq || txFen !== fen) return;
  txTargets = targets;
  txRender();
}

function txExplore(move) {
  const count = txPlayed.length;
  txPlayed = txPlayed.concat(move.uci);
  txLine = { ucis: txPlayed.slice(), fens: (txLine || txList[txIndex]).fens.slice(0, count).concat(move.fen) };
  txBranched = true;
  txFen = move.fen;
  txLast = uciToSquares(move.uci);
  tx.back.disabled = false;
  tx.fwd.disabled = true;
  tx.solve.disabled = false;
  txSay("Trying your own moves. Press Solution to go back.");
  txRender();
}

async function txAttempt(from, to) {
  const puzzle = txList[txIndex], fen = txFen;
  let promotion = null;
  if (needsPromotionMove(fen, from, to)) {
    promotion = await askPromotion(tx.promo, sideToMove(fen)[0]);
  }
  const move = await invoke("scratch_try_move", { fen, from, to, promotion }).catch(() => null);
  if (!move || (txBusy && !txFree) || txFen !== fen || txList[txIndex] !== puzzle) return txRender();
  if (txFree) return txExplore(move);
  // any mate counts, as on Lichess
  const mate = move.san.endsWith("#");
  if (move.uci !== puzzle.ucis[txStep] && !mate) {
    txRate(false);
    // only the first mistake is explained, since it is the one that was rated
    txMiss ||= { puzzle, step: txStep, fen, uci: move.uci, san: move.san, after: move.fen, arrows: [] };
    txSay("Not quite. Try again.", "bad");
    txWrong = to;
    return txRender();
  }
  txFen = move.fen;
  txPlayed = puzzle.ucis.slice(0, txStep).concat(move.uci);
  txLast = uciToSquares(move.uci);
  if (mate || txStep + 1 >= puzzle.ucis.length) {
    txRate(true);
    txDone("Solved!");
    return txAutoNext();
  }
  txBusy = true;
  txRender();
  await new Promise((r) => setTimeout(r, 350));
  if (txList[txIndex] !== puzzle || !txBusy) return;
  txFen = puzzle.fens[txStep + 1];
  txPlayed = puzzle.ucis.slice(0, txStep + 2);
  txLast = uciToSquares(puzzle.ucis[txStep + 1]);
  txStep += 2;
  txBusy = false;
  txSay("Good. Keep going.", "good");
  txRender();
}

let txNoteId = 0;
async function txMaiaNote(puzzle) {
  const note = document.getElementById("tacticsNote"), request = ++txNoteId;
  const rating = Number(tx.rating.value), [first] = puzzle.ucis;
  try {
    await invoke("start_insights_engine", { command: await txModelId() });
    const [startFen, ucis] = txHistory(puzzle, []);
    const data = await invoke("human_moves", {
      startFen, ucis, played: first, ratings: [rating], rating,
    });
    const move = data.moves.find((m) => m.uci === first);
    // a newer puzzle may have finished while Maia was thinking
    if (request !== txNoteId) return;
    note.textContent = move
      ? `Puzzle rated ${puzzle.rating}: Maia ${rating} plays the first move, ${puzzle.sans[0]}, ${hiPct(move.prob)} of the time.`
      : "";
  } catch {
    if (request === txNoteId) note.textContent = "";
  }
}

function txLockEngines(locked) {
  for (const box of [tx.sf, tx.maia]) {
    box.disabled = locked;
    box.checked = !locked && !!txWant[box.id];
  }
  if (!locked) return;
  txArrows = { sf: [], maia: [] };
  tx.sfout.textContent = tx.maiaout.textContent = "";
}

const txWhy = {
  panel: document.getElementById("tacticsWhy"),
  text: document.getElementById("tacticsWhyText"),
  show: document.getElementById("tacticsWhyShow"),
};

async function txExplain(miss) {
  const { puzzle, step, fen, after, san } = miss;
  const white = sideToMove(fen) === "white";
  const best = puzzle.sans[step];
  const analyse = async (at) => (await invoke("engine_lines", { fen: at, depth: 14, multipv: 1 }))[0];
  // engine scores are from White's side, so flip them to the solver's
  const pawns = (line) => (white ? 1 : -1) * (line.mate ? Math.sign(line.mate) * 100 : line.scoreCp / 100);
  const other = white ? "Black" : "White";
  const standing = (line) => {
    const p = pawns(line);
    return p >= 3 ? "still winning" : p >= 1 ? "only slightly better" : p > -1 ? "only equal" : p > -3 ? "worse" : "losing";
  };
  txWhy.panel.hidden = false;
  txWhy.show.hidden = true;
  txWhy.text.textContent = `Checking ${san}…`;
  try {
    const reply = await analyse(after);
    const wanted = best.endsWith("#") ? null : await analyse(puzzle.fens[step]);
    if (txMiss !== miss) return;
    let outcome = `${san} stalemates, so it’s only a draw.`;
    if (reply?.ucis.length) {
      const [answer] = reply.sans;
      const close = wanted && pawns(wanted) - pawns(reply) < 1;
      outcome = close ? `${san} is good too, but not the puzzle’s answer.`
        : reply.mate && pawns(reply) < 0 ? `After ${san}, ${other} plays ${answer}${answer.endsWith("#") ? ", which is checkmate" : " and forces mate"}.`
        : `After ${san}, ${other} plays ${answer} and you’re ${standing(reply)}.`;
    }
    // the engine counts from after the first move, so add that move back
    const mates = best.endsWith("#") ? 1 : wanted.mate && pawns(wanted) > 0 ? Math.abs(wanted.mate) + 1 : 0;
    const gain = mates === 1 ? "is checkmate" : mates ? `forces mate in ${mates}`
      : `leaves you ${standing(wanted).replace(/^(still|only) /, "")}`;
    txWhy.text.replaceChildren(...[outcome, `${best} ${gain}.`].map(
      (text) => Object.assign(document.createElement("span"), { textContent: text })));
    if (!reply?.ucis.length) return;
    miss.answer = `${other} replies ${reply.sans[0]}`;
    const [from, to] = uciToSquares(reply.ucis[0]);
    miss.arrows = [{ from, to, brush: "#e0524d" }];
    txWhy.show.textContent = `Show ${other}’s reply`;
    txWhy.show.hidden = false;
  } catch (err) {
    if (txMiss === miss) txWhy.text.textContent = `Couldn’t check ${san}: ${err}`;
  }
}

txWhy.show.addEventListener("click", () => {
  const { puzzle, step, uci, after } = txMiss;
  txPlayed = puzzle.ucis.slice(0, step).concat(uci);
  txLine = { ucis: txPlayed.slice(), fens: puzzle.fens.slice(0, step).concat(after) };
  txBranched = true;
  tx.solve.disabled = false;
  txFen = after;
  txLast = uciToSquares(uci);
  tx.back.disabled = false;
  tx.fwd.disabled = true;
  txSay(`You played ${txMiss.san}. ${txMiss.answer}.`, "bad");
  txRender();
});

// themes and opening can give the answer away, so they wait until the puzzle is over
function txShowInfo(puzzle, done) {
  const words = (theme) => theme.replace(/([A-Z]|\d+)/g, " $1").toLowerCase();
  const facts = [
    ["Rating", puzzle.rating],
    ["Played", puzzle.plays?.toLocaleString()],
    ["Popularity", puzzle.popularity != null && `${puzzle.popularity} out of 100`],
    ["Your moves", done && Math.ceil(puzzle.ucis.length / 2)],
    ["Themes", done ? puzzle.themes?.map(words).join(", ") : "shown when you finish"],
    ["Opening", done && puzzle.opening],
    ["ID", puzzle.id],
  ].filter(([, value]) => value);
  document.getElementById("tacticsFacts").replaceChildren(...facts.flatMap(([name, value]) => [
    Object.assign(document.createElement("dt"), { textContent: name }),
    Object.assign(document.createElement("dd"), { textContent: value }),
  ]));
  document.getElementById("tacticsGame").hidden = !(done && puzzle.game);
  document.getElementById("tacticsInfo").hidden = false;
}

async function txCopy(button, text) {
  const label = button.textContent;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = "Copied";
    setTimeout(() => (button.textContent = label), 1200);
  } catch {
    txSay(text);
  }
}

document.getElementById("tacticsLink").addEventListener("click", (e) =>
  txCopy(e.currentTarget, `https://lichess.org/training/${txList[txIndex].id}`));
document.getElementById("tacticsGame").addEventListener("click", (e) => txCopy(e.currentTarget, txList[txIndex].game));

function txDone(text) {
  txLockEngines(false);
  txMaiaNote(txList[txIndex]);
  txBusy = true;
  txFree = true;
  txLine = null;
  txBranched = false;
  txDoneStatus = [`${text} ${txList[txIndex].sans.join(" ")}`, text === "Solved!" ? "good" : ""];
  txWrong = null;
  if (txMiss) txExplain(txMiss);
  txShowInfo(txList[txIndex], true);
  tx.hint.disabled = tx.solve.disabled = true;
  tx.next.disabled = txIndex + 1 >= txList.length;
  txSay(`${text} ${txList[txIndex].sans.join(" ")}`, text === "Solved!" ? "good" : "");
  tx.back.disabled = txPlayed.length === 0;
  tx.fwd.disabled = txPlayed.length >= txList[txIndex].ucis.length;
  txRender();
}

function txAutoNext() {
  const list = txList, index = txIndex, played = txPlayed.length;
  if (!tx.auto.checked || tx.sf.checked || tx.maia.checked || txMiss || index + 1 >= list.length) return;
  setTimeout(() => {
    // stay put if the player moved on or is reviewing the moves
    if (txList === list && txIndex === index && txPlayed.length === played && !txBranched && !txSelected) txLoad(index + 1);
  }, 1200);
}

let txLoadId = 0;
function txLoad(index) {
  const puzzle = txList[index];
  txIndex = index;
  txStep = 0;
  txResolved = false;
  txMiss = null;
  txWhy.panel.hidden = true;
  txFree = txBranched = false;
  txLine = null;
  txLockEngines(true);
  txShowScore();
  txFen = puzzle.fen;
  txShowInfo(puzzle, false);
  txLast = null;
  txPlayed = [];
  tx.back.disabled = tx.fwd.disabled = true;
  txBusy = true;
  txClearSelection();
  txFlip = sideToMove(txFen) === "black";
  tx.hint.disabled = tx.solve.disabled = true;
  tx.next.disabled = true;
  const request = ++txLoadId;
  const start = () => {
    if (request !== txLoadId) return;
    txLast = puzzle.setup ? uciToSquares(puzzle.setup) : null;
    txBusy = false;
    tx.hint.disabled = tx.solve.disabled = false;
    txSay(`Puzzle ${index + 1} of ${txList.length}, rated ${puzzle.rating}. ${txFlip ? "Black" : "White"} to move.`);
    txRender();
  };
  // misses saved by older builds have no setup move
  if (!puzzle.setup) return start();
  txSay("Opponent to move…");
  renderChessBoard(tx.board, puzzle.start, { flipped: txFlip });
  setTimeout(start, 600);
}

tx.form.addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!txPath) {
    txSay("Choose a puzzle file first.");
    return;
  }
  txSay("Searching… The first load converts the file and can take a few minutes.");
  e.submitter.disabled = true;
  const [min, max] = txBounds();
  try {
    const found = await invoke("load_puzzles", {
      path: txPath, min, max, theme: tx.theme.value, limit: 50, filters: packFilters(),
    });
    if (found.length) {
      txRedo = false;
      txList = found;
      txFold(true);
      txLoad(0);
    } else {
      txSay("No puzzles match. Widen the rating range.");
    }
  } catch (err) {
    txSay(String(err));
  }
  e.submitter.disabled = false;
});
tx.pick.addEventListener("click", async () => {
  const path = await invoke("pick_puzzle_file").catch(() => null);
  if (!path) return;
  txSetPath(path);
  try { localStorage.setItem("puzzlePath", path); } catch {}
  txSay("Press Load puzzles.");
});
tx.hint.addEventListener("click", () => {
  txRate(false);
  txClearSelection();
  txClick(uciToSquares(txList[txIndex].ucis[txStep])[0]);
});
tx.solve.addEventListener("click", () => {
  if (txFree) {
    txLine = null;
    txBranched = false;
    tx.solve.disabled = true;
    txSay(...txDoneStatus);
    return txSeek(txList[txIndex].ucis.length);
  }
  txRate(false);
  txDone("Solution:");
});
tx.redo.addEventListener("click", () => {
  const due = txDue();
  if (!due.length) return txShowRedo();
  txRedo = true;
  txList = due.map((m) => m.puzzle);
  txLoad(0);
});
try { tx.auto.checked = localStorage.getItem("puzzleAuto") !== "off"; } catch {}
tx.auto.addEventListener("change", () => {
  try { localStorage.setItem("puzzleAuto", tx.auto.checked ? "on" : "off"); } catch {}
});
txShowRedo();
tx.next.addEventListener("click", () => txLoad(txIndex + 1));
tx.back.addEventListener("click", () => txSeek(txPlayed.length - 1));
tx.fwd.addEventListener("click", () => txSeek(txPlayed.length + 1));
for (const box of [tx.sf, tx.maia]) {
  box.addEventListener("change", () => {
    txWant[box.id] = box.checked;
    try { localStorage.setItem("puzzleEngines", JSON.stringify(txWant)); } catch {}
  });
}
for (const el of [tx.sf, tx.maia, tx.rating]) el.addEventListener("change", txRender);
txRender();
