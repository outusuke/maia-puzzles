const PR_SCALE = 173.7178, PR_TAU = 0.75, PR_PUZZLE_RD = 80;

function glicko(p, opponent, score) {
  const mu = (p.r - 1500) / PR_SCALE, phi = p.rd / PR_SCALE;
  const g = 1 / Math.sqrt(1 + 3 * (PR_PUZZLE_RD / PR_SCALE) ** 2 / Math.PI ** 2);
  const e = 1 / (1 + Math.exp(-g * (mu - (opponent - 1500) / PR_SCALE)));
  const v = 1 / (g * g * e * (1 - e));
  const delta = v * g * (score - e);

  // Illinois root-finding for the new volatility
  const a = Math.log(p.vol * p.vol);
  const f = (x) => Math.exp(x) * (delta * delta - phi * phi - v - Math.exp(x)) /
    (2 * (phi * phi + v + Math.exp(x)) ** 2) - (x - a) / (PR_TAU * PR_TAU);
  let A = a, B;
  if (delta * delta > phi * phi + v) B = Math.log(delta * delta - phi * phi - v);
  else {
    let k = 1;
    while (f(a - k * PR_TAU) < 0) k++;
    B = a - k * PR_TAU;
  }
  let fa = f(A), fb = f(B);
  while (Math.abs(B - A) > 1e-6) {
    const C = A + (A - B) * fa / (fb - fa), fc = f(C);
    if (fc * fb <= 0) { A = B; fa = fb; } else fa /= 2;
    B = C; fb = fc;
  }
  const vol = Math.exp(A / 2);
  const phiNew = 1 / Math.sqrt(1 / (phi * phi + vol * vol) + 1 / v);
  const muNew = mu + phiNew * phiNew * g * (score - e);
  return { r: 1500 + PR_SCALE * muNew, rd: Math.min(500, Math.max(45, PR_SCALE * phiNew)), vol };
}
