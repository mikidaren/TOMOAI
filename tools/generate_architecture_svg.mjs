import fs from "node:fs";
import path from "node:path";

const FONT_ZH = "'PingFang SC', 'Microsoft YaHei', 'Noto Sans SC', Inter, Arial, sans-serif";
const FONT_EN = "Inter, 'Helvetica Neue', Helvetica, Arial, sans-serif";

function esc(s) {
  return String(s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function fmt(n) {
  return Number.isInteger(n) ? String(n) : n.toFixed(2).replace(/\.?0+$/, "");
}

function rect(x, y, w, h, opts = {}) {
  const fill = opts.fill ?? "#FFFFFF";
  const stroke = opts.stroke ? ` stroke="${opts.stroke}"` : "";
  const sw = opts.sw ? ` stroke-width="${opts.sw}"` : "";
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  return `  <rect x="${fmt(x)}" y="${fmt(y)}" width="${fmt(w)}" height="${fmt(h)}" fill="${fill}"${stroke}${sw}${dash}/>`;
}

function text(x, y, content, opts = {}) {
  const font = opts.font;
  const size = opts.size ?? 10;
  const weight = opts.weight ?? 400;
  const fill = opts.fill ?? "#111111";
  const anchor = opts.anchor ? ` text-anchor="${opts.anchor}"` : "";
  const ls = opts.ls != null ? ` letter-spacing="${opts.ls}"` : "";
  const extra = opts.extra ? ` ${opts.extra}` : "";
  return `  <text x="${fmt(x)}" y="${fmt(y)}"${anchor} font-family="${font}" font-size="${size}" font-weight="${weight}"${ls} fill="${fill}"${extra}>${esc(content)}</text>`;
}

function chevron(x, y, dir, size = 4.6, sw = 1.6) {
  const s = size;
  let d = "";
  if (dir === "right") d = `M ${fmt(x - s)} ${fmt(y - s * 0.85)} L ${fmt(x)} ${fmt(y)} L ${fmt(x - s)} ${fmt(y + s * 0.85)}`;
  else if (dir === "left") d = `M ${fmt(x + s)} ${fmt(y - s * 0.85)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s)} ${fmt(y + s * 0.85)}`;
  else if (dir === "down") d = `M ${fmt(x - s * 0.85)} ${fmt(y - s)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s * 0.85)} ${fmt(y - s)}`;
  else if (dir === "up") d = `M ${fmt(x - s * 0.85)} ${fmt(y + s)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s * 0.85)} ${fmt(y + s)}`;
  return `  <path d="${d}" fill="none" stroke="#111111" stroke-width="${sw}" stroke-linecap="square" stroke-linejoin="miter"/>`;
}

function line(x1, y1, x2, y2, opts = {}) {
  const sw = opts.sw ?? 1.4;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const out = [`  <line x1="${fmt(x1)}" y1="${fmt(y1)}" x2="${fmt(x2)}" y2="${fmt(y2)}" stroke="#111111" stroke-width="${sw}"${dash}/>`];
  if (opts.arrowEnd) {
    const dir = opts.arrowEndDir ?? inferDir(x1, y1, x2, y2);
    out.push(chevron(x2, y2, dir, opts.headSize ?? (sw >= 2 ? 5.2 : 4.2), opts.headSw ?? Math.min(sw, 1.8)));
  }
  if (opts.arrowStart) {
    const dir = opts.arrowStartDir ?? inferDir(x2, y2, x1, y1);
    out.push(chevron(x1, y1, dir, opts.headSize ?? (sw >= 2 ? 5.2 : 4.2), opts.headSw ?? Math.min(sw, 1.8)));
  }
  return out.join("\n");
}

function polyline(pts, opts = {}) {
  const sw = opts.sw ?? 1.2;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const pStr = pts.map(([px, py]) => `${fmt(px)},${fmt(py)}`).join(" ");
  const out = [`  <polyline points="${pStr}" fill="none" stroke="#111111" stroke-width="${sw}" stroke-linejoin="miter"${dash}/>`];
  if (opts.arrowEnd && pts.length >= 2) {
    const [x1, y1] = pts[pts.length - 2];
    const [x2, y2] = pts[pts.length - 1];
    out.push(chevron(x2, y2, opts.arrowEndDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.0 : 4.2), opts.headSw ?? Math.min(sw, 1.8)));
  }
  if (opts.arrowStart && pts.length >= 2) {
    const [x1, y1] = pts[1];
    const [x2, y2] = pts[0];
    out.push(chevron(x2, y2, opts.arrowStartDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.0 : 4.2), opts.headSw ?? Math.min(sw, 1.8)));
  }
  return out.join("\n");
}

function inferDir(x1, y1, x2, y2) {
  if (Math.abs(x2 - x1) >= Math.abs(y2 - y1)) return x2 >= x1 ? "right" : "left";
  return y2 >= y1 ? "down" : "up";
}

function boxSolid(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2;
  const out = [rect(x, y, w, h, { fill: "#111111" })];
  const totalH = lines.reduce((acc, l) => acc + (l.gap ?? 14), 0);
  let cy = y + (h - totalH) / 2 + (opts.vOffset ?? 10);
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    out.push(text(cx, cy, l.t, {
      font,
      size: l.size ?? (i === 0 ? 10.8 : 8.6),
      weight: l.weight ?? (i === 0 ? 700 : 400),
      fill: l.fill ?? (i === 0 ? "#FFFFFF" : "#D4D4D4"),
      anchor: "middle",
      ls: l.ls ?? (i === 0 ? 0.45 : 0.15),
    }));
    cy += l.gap ?? 14;
  }
  return out.join("\n");
}

function boxDashed(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2;
  const out = [rect(x, y, w, h, { fill: "#FFFFFF", stroke: "#111111", sw: opts.sw ?? 1.25, dash: opts.dash ?? "5 3" })];
  const totalH = lines.reduce((acc, l) => acc + (l.gap ?? 14), 0);
  let cy = y + (h - totalH) / 2 + (opts.vOffset ?? 10);
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    out.push(text(cx, cy, l.t, {
      font,
      size: l.size ?? (i === 0 ? 10.5 : 8.6),
      weight: l.weight ?? (i === 0 ? 700 : 400),
      fill: l.fill ?? (i === 0 ? "#111111" : "#555555"),
      anchor: "middle",
      ls: l.ls ?? (i === 0 ? 0.4 : 0.15),
    }));
    cy += l.gap ?? 14;
  }
  return out.join("\n");
}

function buildSvg(cfg) {
  const f = cfg.font;
  const p = [];

  p.push(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1420 880" width="1420" height="880" role="img" aria-label="${esc(cfg.ariaLabel)}">`);
  p.push(`  <title>${esc(cfg.title)}</title>`);
  p.push(`  <desc>${esc(cfg.subtitle)}</desc>`);
  p.push(rect(0, 0, 1420, 880, { fill: "#FFFFFF" }));

  // Header
  p.push(rect(32, 26, 4, 36, { fill: "#111111" }));
  p.push(text(46, 42, cfg.title, { font: f, size: 16, weight: 800, ls: 1.2, fill: "#111111" }));
  p.push(text(46, 59, cfg.subtitle, { font: f, size: 9.5, weight: 600, ls: 0.9, fill: "#555555" }));
  p.push(rect(1244, 28, 148, 26, { fill: "#FFFFFF", stroke: "#111111", sw: 1.1 }));
  p.push(text(1318, 45, cfg.badge, { font: f, size: 9.5, weight: 700, ls: 0.8, anchor: "middle", fill: "#111111" }));

  // Central double-nested Sovereignty Boundary
  p.push(rect(296, 244, 718, 428, { fill: "none", stroke: "#111111", sw: 1.4, dash: "6 4" }));
  p.push(rect(310, 268, 690, 390, { fill: "none", stroke: "#111111", sw: 1.0, dash: "3 3" }));
  p.push(text(314, 260, cfg.boundaryLeft, { font: f, size: 9.2, weight: 700, ls: 0.8, fill: "#111111" }));
  p.push(text(996, 260, cfg.boundaryRight, { font: f, size: 9.0, weight: 700, ls: 0.7, anchor: "end", fill: "#555555" }));

  // ===== CONNECTORS (rendered underneath boxes for crisp junctions) =====

  // Top Band flows
  p.push(line(660, 126, 660, 152, { sw: 2.0, arrowEnd: true })); // Input -> Router
  p.push(line(438, 178, 508, 178, { sw: 1.2, dash: "4 3", arrowEnd: true })); // Privacy -> Router
  p.push(text(473, 171, cfg.lblPolicy, { font: f, size: 8.5, weight: 600, anchor: "middle", ls: 0.3, fill: "#555555" }));
  p.push(line(882, 178, 812, 178, { sw: 1.2, dash: "4 3", arrowEnd: true })); // Surfaces -> Router
  p.push(text(847, 171, cfg.lblUnified, { font: f, size: 8.5, weight: 600, anchor: "middle", ls: 0.3, fill: "#555555" }));

  // Left Planning dispatch rail from Router bottom-left to P1-P4
  p.push(polyline([[540, 202], [540, 220], [30, 220], [30, 566]], { sw: 1.5 }));
  for (const cy of [320, 402, 484, 566]) {
    p.push(line(30, cy, 46, cy, { sw: 1.4, arrowEnd: true, headSize: 4.0, headSw: 1.4 }));
  }

  // Right collector rail from P1-P4 into Intent Spine
  for (const cy of [320, 402, 484, 566]) {
    p.push(line(252, cy, 268, cy, { sw: 1.2 }));
  }
  p.push(line(268, 320, 268, 566, { sw: 1.2 }));
  p.push(line(268, 446, 322, 446, { sw: 2.0, arrowEnd: true }));

  // Main horizontal execution spine inside boundary
  p.push(line(366, 446, 400, 446, { sw: 2.2, arrowEnd: true })); // Intent IR -> E1
  p.push(line(566, 446, 600, 446, { sw: 2.2, arrowEnd: true })); // E1 -> E2
  p.push(line(780, 446, 814, 446, { sw: 2.2, arrowEnd: true })); // E2 -> E3

  // Recovery & Escalation loops from E3 (planar, zero crossings)
  // 1) Design decision back to Router
  p.push(polyline([[944, 396], [944, 220], [740, 220], [740, 204]], { sw: 1.2, arrowEnd: true, headSize: 4.2, headSw: 1.2 }));
  p.push(rect(798, 210, 96, 17, { fill: "#FFFFFF" }));
  p.push(text(846, 222, cfg.lblDecision, { font: f, size: 8.5, weight: 600, anchor: "middle", ls: 0.3, fill: "#444444" }));

  // 2) Conflict / stale -> R2
  p.push(polyline([[880, 396], [880, 314], [850, 314]], { sw: 1.2, dash: "4 3", arrowEnd: true, headSize: 4.2, headSw: 1.2 }));
  p.push(rect(844, 345, 72, 15, { fill: "#FFFFFF" }));
  p.push(text(880, 356, cfg.lblStale, { font: f, size: 8.1, weight: 600, anchor: "middle", ls: 0.2, fill: "#555555" }));

  // 3) Local deterministic repair -> R1 -> E1
  p.push(polyline([[834, 396], [834, 364], [518, 364], [518, 342]], { sw: 1.2, arrowEnd: true, headSize: 4.2, headSw: 1.2 }));
  p.push(rect(632, 354, 96, 17, { fill: "#FFFFFF" }));
  p.push(text(680, 366, cfg.lblRepair, { font: f, size: 8.5, weight: 600, anchor: "middle", ls: 0.3, fill: "#444444" }));

  p.push(line(450, 340, 450, 394, { sw: 1.2, arrowEnd: true, headSize: 4.2, headSw: 1.2 }));
  p.push(text(456, 370, cfg.lblReval, { font: f, size: 8.1, weight: 600, anchor: "start", ls: 0.2, fill: "#555555" }));

  // Bottom Context & Semantic vertical links to execution spine
  p.push(line(484, 570, 484, 498, { sw: 1.4, arrowStart: true, arrowEnd: true, headSize: 4.0, headSw: 1.3 }));
  p.push(text(490, 538, cfg.lblSemBind, { font: f, size: 8.2, weight: 600, anchor: "start", ls: 0.2, fill: "#444444" }));

  p.push(line(724, 570, 724, 510, { sw: 1.4, arrowStart: true, arrowEnd: true, headSize: 4.0, headSw: 1.3 }));
  p.push(text(730, 542, cfg.lblSnap, { font: f, size: 8.2, weight: 600, anchor: "start", ls: 0.2, fill: "#444444" }));

  p.push(line(898, 570, 898, 498, { sw: 1.2, dash: "4 3", arrowEnd: true, headSize: 4.0, headSw: 1.2 }));
  p.push(text(904, 538, cfg.lblReadback, { font: f, size: 8.2, weight: 600, anchor: "start", ls: 0.2, fill: "#555555" }));

  // Right Commit & Incremental Diff consumers
  p.push(line(980, 446, 1034, 446, { sw: 2.2, arrowEnd: true })); // E3 -> C1
  p.push(rect(990, 427, 34, 14, { fill: "#FFFFFF" }));
  p.push(text(1007, 437, cfg.lblPass, { font: f, size: 8.4, weight: 700, anchor: "middle", ls: 0.3, fill: "#111111" }));
  p.push(line(1152, 446, 1166, 446, { sw: 2.2 })); // C1 -> Diff Bus

  for (const cy of [320, 402, 484, 566]) {
    p.push(line(1192, cy, 1210, cy, { sw: 1.6, arrowEnd: true, headSize: 4.0, headSw: 1.4 }));
  }

  // Planar Semantic Writeback Closed Loop (O4 -> S2 & S1, cleanly inside boundary bottom)
  p.push(polyline([[1304, 594], [1304, 642], [529, 642]], { sw: 1.2 }));
  p.push(line(825, 642, 825, 626, { sw: 1.2, arrowEnd: true, headSize: 4.0, headSw: 1.2 }));
  p.push(line(529, 642, 529, 626, { sw: 1.2, arrowEnd: true, headSize: 4.0, headSw: 1.2 }));
  p.push(rect(1042, 633, 86, 16, { fill: "#FFFFFF" }));
  p.push(text(1085, 644, cfg.lblWriteback, { font: f, size: 8.2, weight: 600, anchor: "middle", ls: 0.25, fill: "#444444" }));

  // Bottom Evaluation Stack arrows UP
  p.push(line(630, 770, 630, 756, { sw: 2.0, arrowEnd: true, headSize: 4.5, headSw: 1.7 }));
  p.push(line(630, 708, 630, 674, { sw: 2.0, arrowEnd: true, headSize: 4.8, headSw: 1.8 }));

  // ===== BOXES =====

  // Top Band
  p.push(boxDashed(f, 535, 82, 250, 44, [
    { t: cfg.input.t, size: 11.2, weight: 700, gap: 15 },
    { t: cfg.input.s, size: 8.7, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxDashed(f, 218, 154, 220, 48, [
    { t: cfg.privacy.t, size: 10.6, weight: 700, gap: 15 },
    { t: cfg.privacy.s, size: 8.5, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxSolid(f, 510, 154, 300, 48, [
    { t: cfg.router.t, size: 11.4, weight: 700, gap: 15 },
    { t: cfg.router.s, size: 8.7, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxDashed(f, 882, 154, 220, 48, [
    { t: cfg.surfaces.t, size: 10.6, weight: 700, gap: 15 },
    { t: cfg.surfaces.s, size: 8.5, gap: 12 },
  ], { vOffset: 10 }));

  // Left Planning Column (P1..P4)
  const pY = [292, 374, 456, 538];
  cfg.planners.forEach((pl, i) => {
    const fn = pl.dashed ? boxDashed : boxSolid;
    p.push(fn(f, 48, pY[i], 204, 56, [
      { t: pl.t, size: 10.5, weight: 700, gap: 15 },
      { t: pl.s, size: 8.4, gap: 12 },
    ], { vOffset: 10 }));
  });

  // Vertical Unified Intent IR Spine
  p.push(rect(324, 294, 42, 322, { fill: "#FFFFFF", stroke: "#111111", sw: 1.25, dash: "5 3" }));
  p.push(text(345, 455, cfg.intentSpine, {
    font: f,
    size: 10.0,
    weight: 700,
    ls: 1.3,
    anchor: "middle",
    fill: "#111111",
    extra: `dominant-baseline="central" transform="rotate(-90 345 455)"`,
  }));

  // Top Recovery Strip inside Boundary (R1, R2)
  p.push(boxDashed(f, 402, 288, 210, 52, [
    { t: cfg.r1.t, size: 10.4, weight: 700, gap: 15 },
    { t: cfg.r1.s, size: 8.4, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxDashed(f, 646, 288, 202, 52, [
    { t: cfg.r2.t, size: 10.4, weight: 700, gap: 15 },
    { t: cfg.r2.s, size: 8.4, gap: 12 },
  ], { vOffset: 10 }));

  // Center Horizontal Execution Spine (E1, E2, E3)
  p.push(boxDashed(f, 402, 396, 164, 100, [
    { t: cfg.e1.t1, size: 10.6, weight: 700, gap: 15 },
    { t: cfg.e1.t2, size: 10.6, weight: 700, gap: 17 },
    { t: cfg.e1.s1, size: 8.4, gap: 13 },
    { t: cfg.e1.s2, size: 8.4, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxSolid(f, 602, 384, 178, 124, [
    { t: cfg.e2.t1, size: 13.4, weight: 800, ls: 0.7, gap: 18 },
    { t: cfg.e2.t2, size: 12.2, weight: 700, ls: 0.5, gap: 20 },
    { t: cfg.e2.s1, size: 9.0, fill: "#E0E0E0", gap: 14 },
    { t: cfg.e2.s2, size: 8.4, fill: "#CCCCCC", gap: 12 },
  ], { vOffset: 11 }));

  p.push(boxDashed(f, 816, 396, 164, 100, [
    { t: cfg.e3.t1, size: 10.6, weight: 700, gap: 15 },
    { t: cfg.e3.t2, size: 10.6, weight: 700, gap: 17 },
    { t: cfg.e3.s1, size: 8.4, gap: 13 },
    { t: cfg.e3.s2, size: 8.4, gap: 12 },
  ], { vOffset: 10 }));

  // Bottom Context & Semantic Strip inside Boundary (S1, S2)
  p.push(boxSolid(f, 402, 570, 254, 54, [
    { t: cfg.s1.t, size: 10.4, weight: 700, gap: 15 },
    { t: cfg.s1.s, size: 8.3, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxDashed(f, 686, 570, 278, 54, [
    { t: cfg.s2.t, size: 10.4, weight: 700, gap: 15 },
    { t: cfg.s2.s, size: 8.3, gap: 12 },
  ], { vOffset: 10 }));

  // Right Commit Gate (C1)
  p.push(boxSolid(f, 1036, 396, 116, 100, [
    { t: cfg.c1.t1, size: 10.6, weight: 700, gap: 15 },
    { t: cfg.c1.t2, size: 10.6, weight: 700, gap: 18 },
    { t: cfg.c1.s1, size: 8.3, gap: 13 },
    { t: cfg.c1.s2, size: 8.3, gap: 12 },
  ], { vOffset: 10 }));

  // Vertical Incremental Diff Bus
  p.push(rect(1168, 296, 24, 318, { fill: "#111111" }));
  p.push(text(1180, 455, cfg.diffBus, {
    font: f,
    size: 9.2,
    weight: 700,
    ls: 1.1,
    anchor: "middle",
    fill: "#FFFFFF",
    extra: `dominant-baseline="central" transform="rotate(-90 1180 455)"`,
  }));

  // 4 Consumer Cards (O1..O4)
  cfg.outputs.forEach((o, i) => {
    p.push(boxSolid(f, 1212, pY[i], 184, 56, [
      { t: o.t, size: 10.2, weight: 700, gap: 15 },
      { t: o.s, size: 8.2, gap: 12 },
    ], { vOffset: 10 }));
  });

  // Bottom Band: Telemetry (left), Benchmark stack (center), Legend (right)
  p.push(boxDashed(f, 48, 712, 320, 104, [
    { t: cfg.telemetry.t, size: 10.6, weight: 700, gap: 19 },
    { t: cfg.telemetry.s1, size: 8.5, gap: 14 },
    { t: cfg.telemetry.s2, size: 8.3, fill: "#666666", gap: 12 },
  ], { vOffset: 11 }));

  p.push(boxSolid(f, 460, 708, 340, 46, [
    { t: cfg.bench.t, size: 10.8, weight: 700, ls: 0.5, gap: 15 },
    { t: cfg.bench.s, size: 8.6, gap: 12 },
  ], { vOffset: 10 }));

  p.push(boxDashed(f, 434, 770, 392, 48, [
    { t: cfg.pilot.t, size: 10.3, weight: 700, ls: 0.4, gap: 15 },
    { t: cfg.pilot.s, size: 8.4, gap: 12 },
  ], { vOffset: 10 }));

  // Legend (OpenRhino-RS exact style)
  p.push(rect(1044, 712, 352, 104, { fill: "#FFFFFF", stroke: "#CCCCCC", sw: 1 }));
  p.push(text(1058, 730, cfg.legendTitle, { font: f, size: 9, weight: 700, ls: 1.0, fill: "#555555" }));

  p.push(rect(1058, 744, 16, 12, { fill: "#111111" }));
  p.push(text(1082, 754, cfg.leg1, { font: f, size: 9.2, weight: 600, fill: "#111111" }));

  p.push(rect(1224, 744, 16, 12, { fill: "#FFFFFF", stroke: "#111111", sw: 1.2, dash: "3 2" }));
  p.push(text(1248, 754, cfg.leg2, { font: f, size: 9.2, weight: 600, fill: "#111111" }));

  p.push(line(1058, 782, 1076, 782, { sw: 2.2, arrowEnd: true, headSize: 4.0, headSw: 1.8 }));
  p.push(text(1084, 786, cfg.leg3, { font: f, size: 9.2, weight: 600, fill: "#111111" }));

  p.push(line(1224, 782, 1242, 782, { sw: 1.2, dash: "3 2", arrowEnd: true, headSize: 4.0, headSw: 1.2 }));
  p.push(text(1250, 786, cfg.leg4, { font: f, size: 9.2, weight: 600, fill: "#111111" }));

  // Footer
  p.push(text(32, 854, cfg.footer, { font: f, size: 9, fill: "#666666" }));

  p.push(`</svg>\n`);
  return p.join("\n");
}

const zh = {
  font: FONT_ZH,
  ariaLabel: "TOMO AI 顶层系统架构图",
  title: "TOMO AI（图谋智能）· 顶层系统架构图",
  subtitle: "AI 原生建筑设计与精确建模系统 · 语义理解 × 结构化指令 × 增量内核协同 × 四层独立验收",
  badge: "ARCHITECTURE v0.1",
  boundaryLeft: "本地确定性与 RUST 精确内核主权边界",
  boundaryRight: "单核真源 · 修订锁 · 独立几何验收",
  lblPolicy: "策略约束",
  lblUnified: "统一协议",
  lblDecision: "需要设计决策",
  lblStale: "冲突/过期",
  lblRepair: "可确定修复",
  lblReval: "局部重验",
  lblSemBind: "语义绑定",
  lblSnap: "选集/快照",
  lblReadback: "独立读回",
  lblPass: "通过",
  lblWriteback: "增量回写",
  intentSpine: "统一结构化设计指令协议 IR",
  diffBus: "增量变更回执 REVISION DIFF",
  input: { t: "多模态建筑设计输入", s: "自然语言 · 选中对象 · 图纸 · 参数" },
  privacy: { t: "隐私权限边界门禁", s: "默认本地绑定 · 摘要外发须授权" },
  router: { t: "意图识别与四分法任务路由", s: "直出预览 · 缺参追问 · 授权推理 · 边界拒绝" },
  surfaces: { t: "多端统一调用入口", s: "AI 面板 · CLI · MCP · Blueprint" },
  planners: [
    { t: "本地确定性规划", s: "高频明确指令 · 零 Token 直出" },
    { t: "建筑技能与参数模板", s: "阵列 · 柱网 · 幕墙 · 塔楼展开" },
    { t: "大模型规划与推理", s: "歧义消解 · 分级摘要按需读取", dashed: true },
    { t: "本地参数求解优化器", s: "日照 · 强排 · 容积率多目标" },
  ],
  r1: { t: "可确定性本地修复", s: "单位 / 格式 / 参数本地重算 (0 LLM)" },
  r2: { t: "原子拒绝与过期作废", s: "失败零写入 · 保留用户手改" },
  e1: { t1: "本地绑定与", t2: "约束校验", s1: "单位换算 · 选集绑定", s2: "预算上限 · 修订锁" },
  e2: { t1: "RUST KERNEL", t2: "SESSION V2", s1: "精确几何草稿与预览", s2: "tomo.brep/2 · 原子阵列/布尔" },
  e3: { t1: "四层独立", t2: "几何验收", s1: "参数 · 几何拓扑闭合", s2: "建筑关系 · 防非预期误改" },
  s1: { t: "轻量化建筑语义与构件依赖", s: "楼层 · 轴网 · 墙/窗洞宿主 · 阵列关系" },
  s2: { t: "当前文档 · 选集与分级场景索引", s: "工程→建筑→楼层→构件→面 · 本地定位" },
  c1: { t1: "用户确认", t2: "原子提交", s1: "幂等同草稿", s2: "一次撤销" },
  outputs: [
    { t: "增量视口与 GPU 缓冲", s: "仅重绘受影响构件 · 复用缓冲" },
    { t: "图纸与精确算量联动", s: "Make2D 平立剖 · 面积工程量" },
    { t: "持续可编辑参数历史", s: "滑块 · 控制点 · Blueprint 双向" },
    { t: "语义与索引增量回写", s: "更新构件依赖与分级摘要" },
  ],
  telemetry: {
    t: "任务级遥测与成本治理",
    s1: "TTVP · 成功任务单价 · 缓存/Token 拆分 · 误改率",
    s2: "默认隔离原始提示词与模型文件",
  },
  bench: { t: "TOMO-AGENTBENCH 公平基准", s: "6 组对照 (A–F) + 无模型确定性回放" },
  pilot: { t: "首轮 12 项机器可读验收用例 (PILOT v0.1)", s: "C1–C5 柱阵列 · N1–N5 护栏 · W1–W2 窗洞移动" },
  legendTitle: "图例说明",
  leg1: "核心引擎 / 权威真源",
  leg2: "门禁 / 协议 / 外部推理",
  leg3: "主干指令 / 事务提交",
  leg4: "策略 / 读回 / 冲突回退",
  footer: "TOMO AI · 顶层架构设计 v0.1 · github.com/mikidaren/TOMOAI · 上游内核基线: OpenRhino-RS (55c9a18)",
};

const en = {
  font: FONT_EN,
  ariaLabel: "TOMO AI Top-Level System Architecture Diagram",
  title: "TOMO AI · SYSTEM ARCHITECTURE",
  subtitle: "AI-NATIVE ARCHITECTURAL DESIGN & EXACT MODELING · SEMANTIC INTENT × INCREMENTAL KERNEL × 4-LAYER VERIFICATION",
  badge: "ARCHITECTURE v0.1",
  boundaryLeft: "LOCAL DETERMINISTIC & RUST KERNEL BOUNDARY",
  boundaryRight: "SINGLE KERNEL TRUTH · REV LOCK · INDEPENDENT VERIFY",
  lblPolicy: "POLICY",
  lblUnified: "UNIFIED",
  lblDecision: "DESIGN DECISION",
  lblStale: "STALE / CONFLICT",
  lblRepair: "LOCAL REPAIR",
  lblReval: "RE-VALIDATE",
  lblSemBind: "SEMANTIC BIND",
  lblSnap: "SELECTION / SNAP",
  lblReadback: "READBACK",
  lblPass: "PASS",
  lblWriteback: "DIFF WRITEBACK",
  intentSpine: "UNIFIED DESIGN INTENT IR",
  diffBus: "INCREMENTAL DIFF RECEIPT",
  input: { t: "MULTIMODAL DESIGN INPUT", s: "Natural Language · Selection · Drawings · Params" },
  privacy: { t: "PRIVACY & AUTH GATE", s: "Local Bind Default · Opt-in Summary" },
  router: { t: "INTENT CLASSIFIER & 4-WAY ROUTER", s: "Preview · Clarify · Authorized LLM · Reject" },
  surfaces: { t: "UNIFIED ENTRY SURFACES", s: "AI Panel · CLI · MCP · Blueprint" },
  planners: [
    { t: "LOCAL DETERMINISTIC PLAN", s: "Explicit Commands · Zero-Token" },
    { t: "ARCH SKILLS & TEMPLATES", s: "Array · Grid · Curtain Wall · Tower" },
    { t: "AUTHORIZED LLM PLANNER", s: "Ambiguity · Tiered Summary Read", dashed: true },
    { t: "LOCAL PARAMETRIC SOLVER", s: "Daylight · FAR · Multi-Objective" },
  ],
  r1: { t: "DETERMINISTIC LOCAL FIX", s: "Unit / Format / Param Recompute (0 LLM)" },
  r2: { t: "ATOMIC REJECT / STALE", s: "Zero Write on Fail · Keep User Edit" },
  e1: { t1: "LOCAL BIND &", t2: "CONSTRAINT GUARD", s1: "Units · Selection Bind", s2: "Budget · Revision Lock" },
  e2: { t1: "RUST KERNEL", t2: "SESSION V2", s1: "Exact Geometry Draft", s2: "tomo.brep/2 · Array / Boolean" },
  e3: { t1: "4-LAYER", t2: "VERIFIER", s1: "Params · B-Rep Topology", s2: "Arch Relations · No Side Effect" },
  s1: { t: "ARCH SEMANTIC & DEPENDENCY GRAPH", s: "Levels · Grids · Wall/Window Host · Array Link" },
  s2: { t: "DOC · SELECTION & TIERED INDEX", s: "Project→Bldg→Level→Element→Face · Local Query" },
  c1: { t1: "USER CONFIRM", t2: "ATOMIC COMMIT", s1: "Idempotent Draft", s2: "1-Step Undo" },
  outputs: [
    { t: "INCREMENTAL VIEWPORT", s: "Affected Meshes Only · GPU Reuse" },
    { t: "DRAWINGS & TAKEOFF", s: "Make2D Elevations · Area / BOQ" },
    { t: "EDITABLE PARAM HISTORY", s: "Sliders · Grips · Blueprint 2-Way" },
    { t: "SEMANTIC WRITEBACK", s: "Update Dependencies & Tiered Index" },
  ],
  telemetry: {
    t: "TASK TELEMETRY & COST METERING",
    s1: "TTVP · Cost/Success · Cache/Token · Side-Effect",
    s2: "Raw Prompts & Model Files Excluded by Default",
  },
  bench: { t: "TOMO-AGENTBENCH SUITE", s: "6 Arms (A–F) + Deterministic Replay" },
  pilot: { t: "12 MACHINE-READABLE PILOT CASES (v0.1)", s: "C1–C5 Column Array · N1–N5 Guards · W1–W2 Opening" },
  legendTitle: "NOTATION",
  leg1: "Core Engine / Truth Anchor",
  leg2: "Gate / Protocol / External LLM",
  leg3: "Exact Intent / TX Commit Flow",
  leg4: "Policy / Readback / Conflict",
  footer: "TOMO AI · Top-Level Architecture v0.1 · github.com/mikidaren/TOMOAI · Upstream Kernel Baseline: OpenRhino-RS (55c9a18)",
};

const outDir = path.resolve("E:/Code/TOMOAI/docs/assets");
fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(path.join(outDir, "architecture-zh.svg"), buildSvg(zh), "utf8");
fs.writeFileSync(path.join(outDir, "architecture-en.svg"), buildSvg(en), "utf8");
console.log("Generated architecture-zh.svg and architecture-en.svg in", outDir);
