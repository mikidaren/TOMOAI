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

function inferDir(x1, y1, x2, y2) {
  if (Math.abs(x2 - x1) >= Math.abs(y2 - y1)) return x2 >= x1 ? "right" : "left";
  return y2 >= y1 ? "down" : "up";
}

function line(x1, y1, x2, y2, opts = {}) {
  const sw = opts.sw ?? 1.6;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const out = [`  <line x1="${fmt(x1)}" y1="${fmt(y1)}" x2="${fmt(x2)}" y2="${fmt(y2)}" stroke="#111111" stroke-width="${sw}"${dash}/>`];
  if (opts.arrowEnd) {
    out.push(chevron(x2, y2, opts.arrowEndDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.2 : 4.4), opts.headSw ?? Math.min(sw, 1.8)));
  }
  if (opts.arrowStart) {
    out.push(chevron(x1, y1, opts.arrowStartDir ?? inferDir(x2, y2, x1, y1), opts.headSize ?? (sw >= 2 ? 5.2 : 4.4), opts.headSw ?? Math.min(sw, 1.8)));
  }
  return out.join("\n");
}

function polyline(pts, opts = {}) {
  const sw = opts.sw ?? 1.4;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const pStr = pts.map(([px, py]) => `${fmt(px)},${fmt(py)}`).join(" ");
  const out = [`  <polyline points="${pStr}" fill="none" stroke="#111111" stroke-width="${sw}" stroke-linejoin="miter"${dash}/>`];
  if (opts.arrowEnd && pts.length >= 2) {
    const [x1, y1] = pts[pts.length - 2];
    const [x2, y2] = pts[pts.length - 1];
    out.push(chevron(x2, y2, opts.arrowEndDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.0 : 4.4), opts.headSw ?? Math.min(sw, 1.8)));
  }
  if (opts.arrowStart && pts.length >= 2) {
    const [x1, y1] = pts[1];
    const [x2, y2] = pts[0];
    out.push(chevron(x2, y2, opts.arrowStartDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.0 : 4.4), opts.headSw ?? Math.min(sw, 1.8)));
  }
  return out.join("\n");
}

function boxSolid(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2;
  const out = [rect(x, y, w, h, { fill: "#111111" })];
  if (lines.length === 1) {
    out.push(text(cx, y + h / 2 + (opts.singleDy ?? 4), lines[0].t, {
      font,
      size: lines[0].size ?? 11.2,
      weight: lines[0].weight ?? 700,
      fill: "#FFFFFF",
      anchor: "middle",
      ls: lines[0].ls ?? 0.45,
    }));
  } else {
    const totalH = lines.reduce((acc, l) => acc + (l.gap ?? 15), 0);
    let cy = y + (h - totalH) / 2 + (opts.vOffset ?? 10.5);
    for (let i = 0; i < lines.length; i++) {
      const l = lines[i];
      out.push(text(cx, cy, l.t, {
        font,
        size: l.size ?? (i === 0 ? 11.2 : 8.8),
        weight: l.weight ?? (i === 0 ? 700 : 400),
        fill: l.fill ?? (i === 0 ? "#FFFFFF" : "#D4D4D4"),
        anchor: "middle",
        ls: l.ls ?? (i === 0 ? 0.45 : 0.15),
      }));
      cy += l.gap ?? 15;
    }
  }
  return out.join("\n");
}

function boxDashed(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2;
  const out = [rect(x, y, w, h, { fill: "#FFFFFF", stroke: "#111111", sw: opts.sw ?? 1.25, dash: opts.dash ?? "5 3" })];
  if (lines.length === 1) {
    out.push(text(cx, y + h / 2 + (opts.singleDy ?? 4), lines[0].t, {
      font,
      size: lines[0].size ?? 10.8,
      weight: lines[0].weight ?? 700,
      fill: "#111111",
      anchor: "middle",
      ls: lines[0].ls ?? 0.4,
    }));
  } else {
    const totalH = lines.reduce((acc, l) => acc + (l.gap ?? 15), 0);
    let cy = y + (h - totalH) / 2 + (opts.vOffset ?? 10.5);
    for (let i = 0; i < lines.length; i++) {
      const l = lines[i];
      out.push(text(cx, cy, l.t, {
        font,
        size: l.size ?? (i === 0 ? 10.8 : 8.8),
        weight: l.weight ?? (i === 0 ? 700 : 400),
        fill: l.fill ?? (i === 0 ? "#111111" : "#555555"),
        anchor: "middle",
        ls: l.ls ?? (i === 0 ? 0.4 : 0.15),
      }));
      cy += l.gap ?? 15;
    }
  }
  return out.join("\n");
}

function pillLabel(font, cx, cy, w, h, label, fill = "#111111") {
  return [
    rect(cx - w / 2, cy - h / 2, w, h, { fill: "#FFFFFF", stroke: "#111111", sw: 0.9, dash: "3 2" }),
    text(cx, cy + 3.2, label, { font, size: 8.6, weight: 700, anchor: "middle", ls: 0.3, fill }),
  ].join("\n");
}

function buildSvg(cfg) {
  const f = cfg.font;
  const p = [];

  p.push(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1420 850" width="1420" height="850" role="img" aria-label="${esc(cfg.ariaLabel)}">`);
  p.push(`  <title>${esc(cfg.title)}</title>`);
  p.push(`  <desc>${esc(cfg.subtitle)}</desc>`);
  p.push(rect(0, 0, 1420, 850, { fill: "#FFFFFF" }));

  // OpenRhino-RS style Header
  p.push(rect(32, 26, 4, 36, { fill: "#111111" }));
  p.push(text(46, 42, cfg.title, { font: f, size: 16, weight: 800, ls: 1.2, fill: "#111111" }));
  p.push(text(46, 59, cfg.subtitle, { font: f, size: 9.5, weight: 600, ls: 0.9, fill: "#555555" }));
  p.push(rect(1240, 28, 148, 26, { fill: "#FFFFFF", stroke: "#111111", sw: 1.1 }));
  p.push(text(1314, 45, cfg.badge, { font: f, size: 9.5, weight: 700, ls: 0.8, anchor: "middle", fill: "#111111" }));

  // ===== EXACT 19 EDGES (drawn underneath boxes for crisp junctions) =====

  // 1. A -> B
  p.push(line(470, 134, 470, 164, { sw: 2.0, arrowEnd: true }));

  // 2. B -> C
  p.push(polyline([[470, 212], [470, 231], [245, 231], [245, 248]], { sw: 1.6, arrowEnd: true, headSize: 4.4, headSw: 1.6 }));
  // 3. B -> D
  p.push(line(470, 212, 470, 248, { sw: 1.6, arrowEnd: true, headSize: 4.4, headSw: 1.6 }));
  // 4. B -> E
  p.push(polyline([[470, 212], [470, 231], [695, 231], [695, 248]], { sw: 1.6, arrowEnd: true, headSize: 4.4, headSw: 1.6 }));

  // 5. C -> F
  p.push(polyline([[245, 298], [245, 326], [470, 326], [470, 352]], { sw: 1.6 }));
  // 7. E -> F
  p.push(polyline([[695, 298], [695, 326], [470, 326], [470, 352]], { sw: 1.6 }));
  // 6. D -> F (draws final crisp arrowhead into F)
  p.push(line(470, 298, 470, 352, { sw: 2.0, arrowEnd: true }));

  // 8. G <--> F (bidirectional solid)
  p.push(line(612, 388, 868, 388, { sw: 1.8, arrowStart: true, arrowEnd: true, headSize: 4.6, headSw: 1.7 }));

  // 9. H --> F (dashed context read)
  p.push(polyline([[870, 274], [828, 274], [828, 368], [612, 368]], { sw: 1.3, dash: "4 3", arrowEnd: true, headSize: 4.3, headSw: 1.3 }));

  // 10. F -> I
  p.push(line(470, 404, 470, 444, { sw: 2.2, arrowEnd: true }));
  // 11. I -> J
  p.push(line(470, 494, 470, 528, { sw: 2.2, arrowEnd: true }));
  // 12. J -> K
  p.push(line(470, 588, 470, 622, { sw: 2.2, arrowEnd: true }));
  // 13. K -> L
  p.push(line(470, 672, 470, 710, { sw: 2.2, arrowEnd: true }));

  // 14. L -->|可确定修复| I
  p.push(polyline([[330, 728], [114, 728], [114, 470], [328, 470]], { sw: 1.3, dash: "4 3", arrowEnd: true, headSize: 4.4, headSw: 1.3 }));
  p.push(pillLabel(f, 220, 470, cfg.lblFixW, 20, cfg.lblFix));

  // 15. L -->|需要设计决策| B
  p.push(polyline([[330, 750], [54, 750], [54, 189], [348, 189]], { sw: 1.3, dash: "4 3", arrowEnd: true, headSize: 4.4, headSw: 1.3 }));
  p.push(pillLabel(f, 198, 189, cfg.lblDecW, 20, cfg.lblDec));

  // 16. L -->|通过| M
  p.push(line(610, 739, 868, 739, { sw: 2.2, arrowEnd: true }));
  p.push(pillLabel(f, 739, 739, cfg.lblPassW, 20, cfg.lblPass));

  // 17. M -> O
  p.push(line(995, 713, 995, 586, { sw: 2.0, arrowEnd: true }));
  // 18. M -> N
  p.push(polyline([[995, 650], [1272, 650], [1272, 586]], { sw: 2.0, arrowEnd: true }));

  // 19. O -> G
  p.push(line(995, 534, 995, 406, { sw: 1.8, arrowEnd: true }));

  // ===== EXACT 15 NODES (A–O) =====

  // A: 用户输入
  p.push(boxDashed(f, 310, 86, 320, 48, cfg.A, { vOffset: 10.5 }));

  // B: 意图识别与任务路由
  p.push(boxSolid(f, 350, 166, 240, 46, cfg.B));

  // C, D, E: 规划三分支
  p.push(boxSolid(f, 150, 250, 190, 48, cfg.C));
  p.push(boxSolid(f, 375, 250, 190, 48, cfg.D));
  p.push(boxDashed(f, 600, 250, 190, 48, cfg.E));

  // H: 当前文档、选集与场景索引
  p.push(boxDashed(f, 870, 250, 250, 48, cfg.H));

  // F: 统一的结构化设计指令
  p.push(boxSolid(f, 330, 354, 280, 50, cfg.F));

  // G: 建筑语义与构件依赖关系
  p.push(boxSolid(f, 870, 354, 250, 50, cfg.G));

  // I: 参数、约束与权限校验
  p.push(boxDashed(f, 330, 446, 280, 48, cfg.I));

  // J: Rust KernelSession (Focal Anchor)
  p.push(boxSolid(f, 330, 530, 280, 58, cfg.J));

  // K: 精确几何预览
  p.push(boxSolid(f, 330, 624, 280, 48, cfg.K));

  // L: 独立几何及设计验收 (Double-Dashed Gate)
  p.push(rect(330, 712, 280, 54, { fill: "#FFFFFF", stroke: "#111111", sw: 1.4, dash: "6 4" }));
  p.push(rect(336, 718, 268, 42, { fill: "#FFFFFF", stroke: "#111111", sw: 1.0, dash: "3 3" }));
  p.push(text(470, 743, cfg.L[0].t, {
    font: f,
    size: cfg.L[0].size ?? 11.0,
    weight: 700,
    ls: cfg.L[0].ls ?? 0.45,
    anchor: "middle",
    fill: "#111111",
  }));

  // M: 用户确认与原子提交
  p.push(boxSolid(f, 870, 713, 250, 52, cfg.M));

  // O: 可编辑参数与操作历史
  p.push(boxDashed(f, 870, 534, 250, 50, cfg.O));

  // N: 增量视口、算量与图纸更新
  p.push(boxSolid(f, 1156, 534, 232, 50, cfg.N));

  // ===== LEGEND (OpenRhino-RS exact style) =====
  p.push(rect(1156, 684, 232, 114, { fill: "#FFFFFF", stroke: "#CCCCCC", sw: 1 }));
  p.push(text(1170, 703, cfg.legendTitle, { font: f, size: 9, weight: 700, ls: 1.0, fill: "#555555" }));

  p.push(rect(1170, 716, 16, 11, { fill: "#111111" }));
  p.push(text(1194, 725, cfg.leg1, { font: f, size: 9.0, weight: 600, fill: "#111111" }));

  p.push(rect(1170, 736, 16, 11, { fill: "#FFFFFF", stroke: "#111111", sw: 1.2, dash: "3 2" }));
  p.push(text(1194, 745, cfg.leg2, { font: f, size: 9.0, weight: 600, fill: "#111111" }));

  p.push(line(1170, 761, 1188, 761, { sw: 2.0, arrowEnd: true, headSize: 3.8, headSw: 1.6 }));
  p.push(text(1194, 764.5, cfg.leg3, { font: f, size: 9.0, weight: 600, fill: "#111111" }));

  p.push(line(1170, 780, 1188, 780, { sw: 1.3, dash: "4 3", arrowEnd: true, headSize: 3.8, headSw: 1.2 }));
  p.push(text(1194, 783.5, cfg.leg4, { font: f, size: 9.0, weight: 600, fill: "#111111" }));

  // Footer
  p.push(text(32, 826, cfg.footer, { font: f, size: 9, fill: "#666666" }));

  p.push(`</svg>\n`);
  return p.join("\n");
}

const zh = {
  font: FONT_ZH,
  ariaLabel: "TOMO AI 顶层架构图",
  title: "TOMO AI · 顶层架构图",
  subtitle: "AI 原生建筑设计与精确建模系统 · 15 节点主干闭环（严格对应 Astra 顶层架构）",
  badge: "ARCHITECTURE v0.1",
  lblFix: "可确定修复",
  lblFixW: 74,
  lblDec: "需要设计决策",
  lblDecW: 86,
  lblPass: "通过",
  lblPassW: 48,
  A: [
    { t: "用户输入", size: 11.2, weight: 700, gap: 15 },
    { t: "自然语言、选择对象、图纸、参数", size: 8.8, gap: 12 },
  ],
  B: [{ t: "意图识别与任务路由", size: 11.2 }],
  C: [{ t: "本地确定性规划", size: 10.6 }],
  D: [{ t: "建筑技能与参数模板", size: 10.6 }],
  E: [{ t: "大模型规划与复杂推理", size: 10.4 }],
  F: [{ t: "统一的结构化设计指令", size: 11.2 }],
  G: [{ t: "建筑语义与构件依赖关系", size: 10.8 }],
  H: [{ t: "当前文档、选集与场景索引", size: 10.4 }],
  I: [{ t: "参数、约束与权限校验", size: 10.6 }],
  J: [{ t: "Rust KernelSession", size: 13.0, ls: 0.6 }],
  K: [{ t: "精确几何预览", size: 11.2 }],
  L: [{ t: "独立几何及设计验收", size: 11.2 }],
  M: [{ t: "用户确认与原子提交", size: 11.0 }],
  N: [{ t: "增量视口、算量与图纸更新", size: 10.4 }],
  O: [{ t: "可编辑参数与操作历史", size: 10.6 }],
  legendTitle: "图例说明",
  leg1: "核心模块 / 执行锚点",
  leg2: "输入 / 校验 / 外部推理 / 历史",
  leg3: "主干指令与提交流",
  leg4: "反馈回路与上下文读取",
  footer: "TOMO AI · 顶层架构设计 v0.1 · github.com/mikidaren/TOMOAI",
};

const en = {
  font: FONT_EN,
  ariaLabel: "TOMO AI System Architecture Diagram",
  title: "TOMO AI · SYSTEM ARCHITECTURE",
  subtitle: "AI-NATIVE ARCHITECTURAL DESIGN & EXACT MODELING · 15-NODE CLOSED LOOP (1:1 ASTRA SPEC)",
  badge: "ARCHITECTURE v0.1",
  lblFix: "DETERMINISTIC FIX",
  lblFixW: 112,
  lblDec: "DESIGN DECISION",
  lblDecW: 104,
  lblPass: "PASS",
  lblPassW: 52,
  A: [
    { t: "USER INPUT", size: 10.8, weight: 700, gap: 15 },
    { t: "Natural Language · Selection · Drawings · Params", size: 8.3, gap: 12 },
  ],
  B: [{ t: "INTENT RECOGNITION & TASK ROUTING", size: 9.0, ls: 0.25 }],
  C: [{ t: "LOCAL DETERMINISTIC PLANNING", size: 8.4, ls: 0.2 }],
  D: [{ t: "ARCH SKILLS & PARAMETRIC TEMPLATES", size: 8.0, ls: 0.1 }],
  E: [{ t: "LLM PLANNING & COMPLEX REASONING", size: 8.0, ls: 0.1 }],
  F: [{ t: "UNIFIED STRUCTURED DESIGN COMMANDS", size: 9.4, ls: 0.25 }],
  G: [{ t: "ARCH SEMANTICS & DEPENDENCIES", size: 9.0, ls: 0.25 }],
  H: [{ t: "DOC, SELECTION & SCENE INDEX", size: 8.8, ls: 0.25 }],
  I: [{ t: "PARAM, CONSTRAINT & PERMISSION CHECK", size: 8.8, ls: 0.2 }],
  J: [{ t: "RUST KERNELSESSION", size: 12.2, ls: 0.6 }],
  K: [{ t: "EXACT GEOMETRY PREVIEW", size: 10.0, ls: 0.3 }],
  L: [{ t: "INDEPENDENT GEOMETRY & DESIGN VERIFY", size: 8.8, ls: 0.2 }],
  M: [{ t: "USER CONFIRM & ATOMIC COMMIT", size: 9.0, ls: 0.25 }],
  N: [{ t: "INCREMENTAL VIEWPORT & DRAWINGS", size: 8.5, ls: 0.2 }],
  O: [{ t: "EDITABLE PARAMS & OP HISTORY", size: 9.0, ls: 0.2 }],
  legendTitle: "NOTATION",
  leg1: "Core Module / Anchor",
  leg2: "Input / Check / LLM / History",
  leg3: "Primary Command / Commit Flow",
  leg4: "Feedback Loop / Context Read",
  footer: "TOMO AI · Top-Level Architecture v0.1 · github.com/mikidaren/TOMOAI",
};

const outDir = path.resolve("E:/Code/TOMOAI/docs/assets");
fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(path.join(outDir, "architecture-zh.svg"), buildSvg(zh), "utf8");
fs.writeFileSync(path.join(outDir, "architecture-en.svg"), buildSvg(en), "utf8");
console.log("Regenerated exact 15-node architecture-zh.svg and architecture-en.svg in", outDir);
