import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const FONT_ZH = "'PingFang SC', 'Microsoft YaHei', 'Noto Sans SC', Inter, Arial, sans-serif";
const FONT_EN = "Inter, 'Helvetica Neue', Helvetica, Arial, sans-serif";
const RED = "#D92626";
const INK = "#111111";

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
  const fill = opts.fill ?? INK;
  const anchor = opts.anchor ? ` text-anchor="${opts.anchor}"` : "";
  const ls = opts.ls != null ? ` letter-spacing="${opts.ls}"` : "";
  const extra = opts.extra ? ` ${opts.extra}` : "";
  return `  <text x="${fmt(x)}" y="${fmt(y)}"${anchor} font-family="${font}" font-size="${size}" font-weight="${weight}"${ls} fill="${fill}"${extra}>${esc(content)}</text>`;
}

function chevron(x, y, dir, size = 4.6, sw = 1.6, stroke = INK) {
  const s = size;
  let d = "";
  if (dir === "right") d = `M ${fmt(x - s)} ${fmt(y - s * 0.85)} L ${fmt(x)} ${fmt(y)} L ${fmt(x - s)} ${fmt(y + s * 0.85)}`;
  else if (dir === "left") d = `M ${fmt(x + s)} ${fmt(y - s * 0.85)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s)} ${fmt(y + s * 0.85)}`;
  else if (dir === "down") d = `M ${fmt(x - s * 0.85)} ${fmt(y - s)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s * 0.85)} ${fmt(y - s)}`;
  else if (dir === "up") d = `M ${fmt(x - s * 0.85)} ${fmt(y + s)} L ${fmt(x)} ${fmt(y)} L ${fmt(x + s * 0.85)} ${fmt(y + s)}`;
  return `  <path d="${d}" fill="none" stroke="${stroke}" stroke-width="${sw}" stroke-linecap="square" stroke-linejoin="miter"/>`;
}

function inferDir(x1, y1, x2, y2) {
  if (Math.abs(x2 - x1) >= Math.abs(y2 - y1)) return x2 >= x1 ? "right" : "left";
  return y2 >= y1 ? "down" : "up";
}

function line(x1, y1, x2, y2, opts = {}) {
  const sw = opts.sw ?? 1.6;
  const stroke = opts.stroke ?? INK;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const out = [`  <line x1="${fmt(x1)}" y1="${fmt(y1)}" x2="${fmt(x2)}" y2="${fmt(y2)}" stroke="${stroke}" stroke-width="${sw}"${dash}/>`];
  if (opts.arrowEnd) {
    out.push(chevron(x2, y2, opts.arrowEndDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.2 : 4.4), opts.headSw ?? Math.min(sw, 1.8), stroke));
  }
  if (opts.arrowStart) {
    out.push(chevron(x1, y1, opts.arrowStartDir ?? inferDir(x2, y2, x1, y1), opts.headSize ?? (sw >= 2 ? 5.2 : 4.4), opts.headSw ?? Math.min(sw, 1.8), stroke));
  }
  return out.join("\n");
}

function polyline(pts, opts = {}) {
  const sw = opts.sw ?? 1.4;
  const stroke = opts.stroke ?? INK;
  const dash = opts.dash ? ` stroke-dasharray="${opts.dash}"` : "";
  const pStr = pts.map(([px, py]) => `${fmt(px)},${fmt(py)}`).join(" ");
  const out = [`  <polyline points="${pStr}" fill="none" stroke="${stroke}" stroke-width="${sw}" stroke-linejoin="miter"${dash}/>`];
  if (opts.arrowEnd && pts.length >= 2) {
    const [x1, y1] = pts[pts.length - 2];
    const [x2, y2] = pts[pts.length - 1];
    out.push(chevron(x2, y2, opts.arrowEndDir ?? inferDir(x1, y1, x2, y2), opts.headSize ?? (sw >= 2 ? 5.0 : 4.4), opts.headSw ?? Math.min(sw, 1.8), stroke));
  }
  if (opts.arrowStart && pts.length >= 2) {
    const [x1, y1] = pts[1];
    const [x2, y2] = pts[0];
    out.push(chevron(x2, y2, opts.arrowStartDir ?? inferDir(x1, y1, x2, y1), opts.headSize ?? (sw >= 2 ? 5.0 : 4.4), opts.headSw ?? Math.min(sw, 1.8), stroke));
  }
  return out.join("\n");
}

function renderLines(font, cx, y, h, lines, opts = {}) {
  const out = [];
  const defaultTitleFill = opts.titleFill ?? INK;
  const defaultSubFill = opts.subFill ?? "#555555";
  if (lines.length === 1) {
    out.push(text(cx, y + h / 2 + (opts.singleDy ?? 4), lines[0].t, {
      font,
      size: lines[0].size ?? 11.0,
      weight: lines[0].weight ?? 700,
      fill: lines[0].fill ?? defaultTitleFill,
      anchor: "middle",
      ls: lines[0].ls ?? 0.35,
    }));
  } else {
    const totalH = lines.reduce((acc, l) => acc + (l.gap ?? 15), 0);
    let cy = y + (h - totalH) / 2 + (opts.vOffset ?? 11.0);
    for (let i = 0; i < lines.length; i++) {
      const l = lines[i];
      out.push(text(cx, cy, l.t, {
        font,
        size: l.size ?? (i === 0 ? 10.6 : 8.1),
        weight: l.weight ?? (i === 0 ? 700 : 400),
        fill: l.fill ?? (i === 0 ? defaultTitleFill : defaultSubFill),
        anchor: "middle",
        ls: l.ls ?? (i === 0 ? 0.3 : 0.08),
      }));
      cy += l.gap ?? 15;
    }
  }
  return out;
}

function boxSolid(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2 + (opts.accentLeft ? 1.5 : 0);
  const out = [rect(x, y, w, h, { fill: INK })];
  if (opts.accentTop) out.push(rect(x, y, w, opts.accentTopH ?? 4, { fill: opts.accentTop }));
  if (opts.accentBottom) out.push(rect(x, y + h - (opts.accentBottomH ?? 4), w, opts.accentBottomH ?? 4, { fill: opts.accentBottom }));
  if (opts.accentLeft) out.push(rect(x, y, opts.accentLeftW ?? 4, h, { fill: opts.accentLeft }));
  out.push(...renderLines(font, cx, y, h, lines, { ...opts, titleFill: "#FFFFFF", subFill: "#D4D4D4" }));
  return out.join("\n");
}

function boxDashed(font, x, y, w, h, lines, opts = {}) {
  const cx = x + w / 2 + (opts.accentLeft ? 1.5 : 0);
  const out = [rect(x, y, w, h, { fill: "#FFFFFF", stroke: opts.stroke ?? INK, sw: opts.sw ?? 1.25, dash: opts.dash ?? "5 3" })];
  if (opts.accentLeft) out.push(rect(x, y, opts.accentLeftW ?? 4, h, { fill: opts.accentLeft }));
  out.push(...renderLines(font, cx, y, h, lines, { ...opts, titleFill: opts.titleFill ?? INK, subFill: "#555555" }));
  return out.join("\n");
}

function pillLabel(font, cx, cy, w, h, label, opts = {}) {
  const stroke = opts.stroke ?? INK;
  const fill = opts.fill ?? stroke;
  return [
    rect(cx - w / 2, cy - h / 2, w, h, { fill: "#FFFFFF", stroke, sw: opts.sw ?? 1.0, dash: opts.dash ?? "3 2" }),
    text(cx, cy + 3.1, label, { font, size: opts.size ?? 8.2, weight: 700, anchor: "middle", ls: 0.25, fill }),
  ].join("\n");
}

function buildSvg(cfg) {
  const f = cfg.font;
  const p = [];

  p.push(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1420 850" width="1420" height="850" role="img" aria-label="${esc(cfg.ariaLabel)}">`);
  p.push(`  <title>${esc(cfg.title)}</title>`);
  p.push(`  <desc>${esc(cfg.subtitle)}</desc>`);
  p.push(rect(0, 0, 1420, 850, { fill: "#FFFFFF" }));

  // Header (exact Astra geometry + Signal Red accent bar)
  p.push(rect(32, 26, 4, 36, { fill: RED }));
  p.push(text(46, 42, cfg.title, { font: f, size: 16, weight: 800, ls: 1.2, fill: INK }));
  p.push(text(46, 59, cfg.subtitle, { font: f, size: 9.5, weight: 600, ls: 0.8, fill: "#555555" }));
  p.push(rect(1240, 28, 148, 26, { fill: "#FFFFFF", stroke: INK, sw: 1.1 }));
  p.push(rect(1240, 28, 4, 26, { fill: RED }));
  p.push(text(1316, 45, cfg.badge, { font: f, size: 9.5, weight: 700, ls: 0.8, anchor: "middle", fill: INK }));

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
  // 6. D -> F (final crisp arrowhead into F)
  p.push(line(470, 298, 470, 352, { sw: 2.0, arrowEnd: true }));

  // 8. G <--> F (bidirectional solid)
  p.push(line(612, 388, 868, 388, { sw: 1.8, arrowStart: true, arrowEnd: true, headSize: 4.6, headSw: 1.7 }));

  // 9. H --> F (dashed context/evidence read)
  p.push(polyline([[870, 274], [828, 274], [828, 368], [612, 368]], { sw: 1.3, stroke: "#555555", dash: "4 3", arrowEnd: true, headSize: 4.3, headSw: 1.3 }));

  // 10–13. Safety-gated execution spine (Signal Red): F -> I -> J -> K -> L
  p.push(line(470, 404, 470, 444, { sw: 2.2, stroke: RED, arrowEnd: true }));
  p.push(line(470, 494, 470, 528, { sw: 2.2, stroke: RED, arrowEnd: true }));
  p.push(line(470, 588, 470, 622, { sw: 2.2, stroke: RED, arrowEnd: true }));
  p.push(line(470, 672, 470, 710, { sw: 2.2, stroke: RED, arrowEnd: true }));

  // 14. L -->|可确定修复 / 局改| I
  p.push(polyline([[330, 728], [114, 728], [114, 470], [328, 470]], { sw: 1.3, stroke: "#555555", dash: "4 3", arrowEnd: true, headSize: 4.4, headSw: 1.3 }));
  p.push(pillLabel(f, 220, 470, cfg.lblFixW, 20, cfg.lblFix, { stroke: "#555555", fill: INK }));

  // 15. L -->|缺证 / 需设计决策| B
  p.push(polyline([[330, 750], [54, 750], [54, 189], [348, 189]], { sw: 1.3, stroke: RED, dash: "4 3", arrowEnd: true, headSize: 4.4, headSw: 1.3 }));
  p.push(pillLabel(f, 198, 189, cfg.lblDecW, 20, cfg.lblDec, { stroke: RED, fill: RED }));

  // 16. L -->|通过| M (Signal Red)
  p.push(line(610, 739, 868, 739, { sw: 2.2, stroke: RED, arrowEnd: true }));
  p.push(pillLabel(f, 739, 739, cfg.lblPassW, 20, cfg.lblPass, { stroke: RED, fill: RED, dash: "none" }));

  // 17. M -> O
  p.push(line(995, 713, 995, 586, { sw: 2.0, arrowEnd: true }));
  // 18. M -> N
  p.push(polyline([[995, 650], [1272, 650], [1272, 586]], { sw: 2.0, arrowEnd: true }));

  // 19. O -> G
  p.push(line(995, 534, 995, 406, { sw: 1.8, arrowEnd: true }));

  // ===== EXACT 15 NODES (A–O) =====

  // A: 用户输入与本地资料
  p.push(boxDashed(f, 310, 86, 320, 48, cfg.A, { vOffset: 10.5 }));

  // B: 意图识别与任务路由
  p.push(boxSolid(f, 350, 166, 240, 46, cfg.B, { vOffset: 10.0 }));

  // C, D, E: 规划三分支
  p.push(boxSolid(f, 150, 250, 190, 48, cfg.C, { vOffset: 10.5 }));
  p.push(boxSolid(f, 375, 250, 190, 48, cfg.D, { vOffset: 10.5 }));
  p.push(boxDashed(f, 600, 250, 190, 48, cfg.E, { vOffset: 10.5 }));

  // H: 文档、图纸证据与场景索引
  p.push(boxDashed(f, 870, 250, 250, 48, cfg.H, { vOffset: 10.5 }));

  // F: 统一结构化设计提案
  p.push(boxSolid(f, 330, 354, 280, 50, cfg.F, { vOffset: 10.5 }));

  // G: 建筑语义与构件依赖
  p.push(boxSolid(f, 870, 354, 250, 50, cfg.G, { vOffset: 10.5 }));

  // I: 参数、授权与预算校验 (Signal Red Gate)
  p.push(boxDashed(f, 330, 446, 280, 48, cfg.I, { stroke: RED, sw: 1.4, accentLeft: RED, accentLeftW: 4, titleFill: RED, vOffset: 10.5 }));

  // J: TOMO3D Rust KernelSession (Focal Host Anchor)
  p.push(boxSolid(f, 330, 530, 280, 58, cfg.J, { accentTop: RED, accentTopH: 4, vOffset: 11.5 }));

  // K: 精确几何与原生 PNG 预览
  p.push(boxSolid(f, 330, 624, 280, 48, cfg.K, { vOffset: 10.5 }));

  // L: 独立几何与双代理视觉验收 (Double-Dashed Red Outer Gate)
  p.push(rect(330, 712, 280, 54, { fill: "#FFFFFF", stroke: RED, sw: 1.5, dash: "6 4" }));
  p.push(rect(336, 718, 268, 42, { fill: "#FFFFFF", stroke: INK, sw: 1.0, dash: "3 3" }));
  p.push(...renderLines(f, 470, 712, 54, cfg.L, { titleFill: INK, subFill: "#555555", vOffset: 11.0 }));

  // M: 用户确认与原子提交 (Signal Red Commit Anchor)
  p.push(boxSolid(f, 870, 713, 250, 52, cfg.M, { accentBottom: RED, accentBottomH: 4, vOffset: 10.5 }));

  // O: 可编辑参数与操作历史
  p.push(boxDashed(f, 870, 534, 250, 50, cfg.O, { vOffset: 10.5 }));

  // N: 增量视口、图纸与基准回执
  p.push(boxSolid(f, 1156, 534, 232, 50, cfg.N, { vOffset: 10.5 }));

  // ===== LEGEND (exact Astra box style, updated with red spine) =====
  p.push(rect(1156, 668, 232, 130, { fill: "#FFFFFF", stroke: "#CCCCCC", sw: 1 }));
  p.push(text(1170, 687, cfg.legendTitle, { font: f, size: 9, weight: 700, ls: 1.0, fill: "#555555" }));

  p.push(rect(1170, 700, 16, 11, { fill: INK }));
  p.push(text(1194, 709, cfg.leg1, { font: f, size: 8.8, weight: 600, fill: INK }));

  p.push(rect(1170, 720, 16, 11, { fill: "#FFFFFF", stroke: INK, sw: 1.2, dash: "3 2" }));
  p.push(text(1194, 729, cfg.leg2, { font: f, size: 8.8, weight: 600, fill: INK }));

  p.push(line(1170, 745, 1188, 745, { sw: 2.0, stroke: RED, arrowEnd: true, headSize: 3.8, headSw: 1.6 }));
  p.push(text(1194, 748.5, cfg.legRed, { font: f, size: 8.8, weight: 600, fill: RED }));

  p.push(line(1170, 764, 1188, 764, { sw: 2.0, stroke: INK, arrowEnd: true, headSize: 3.8, headSw: 1.6 }));
  p.push(text(1194, 767.5, cfg.leg3, { font: f, size: 8.8, weight: 600, fill: INK }));

  p.push(line(1170, 783, 1188, 783, { sw: 1.3, stroke: "#555555", dash: "4 3", arrowEnd: true, headSize: 3.8, headSw: 1.2 }));
  p.push(text(1194, 786.5, cfg.leg4, { font: f, size: 8.8, weight: 600, fill: INK }));

  // Footer
  p.push(text(32, 826, cfg.footer, { font: f, size: 9, fill: "#666666" }));

  p.push(`</svg>\n`);
  return p.join("\n");
}

const zh = {
  font: FONT_ZH,
  ariaLabel: "TOMOAI 顶层架构图",
  title: "TOMOAI · 顶层架构图",
  subtitle: "AI 原生建筑规划与精确建模闭环 · 纯 RUST 核心 · 15 节点主干（设计基线 v0.4）",
  badge: "ARCHITECTURE v0.4",
  lblFix: "可确定修复 / 局改",
  lblFixW: 102,
  lblDec: "缺证 / 需设计决策",
  lblDecW: 104,
  lblPass: "通过",
  lblPassW: 52,
  A: [
    { t: "用户输入与本地资料", size: 10.8, weight: 700, gap: 15 },
    { t: "自然语言 · 选集 · DWG / DXF / PDF / 照片", size: 8.2, gap: 12 },
  ],
  B: [
    { t: "意图识别与任务路由", size: 10.6, weight: 700, gap: 14 },
    { t: "ask · desktop-session · Quick / Pro", size: 7.9, gap: 12 },
  ],
  C: [
    { t: "本地确定性规划", size: 10.2, weight: 700, gap: 14 },
    { t: "阵列 · 移动 · 洞口 · 列阵优化", size: 7.8, gap: 12 },
  ],
  D: [
    { t: "建筑知识库与建模 Skills", size: 9.8, weight: 700, gap: 14 },
    { t: "568 构造卡 · 3 套 Skills · 阶梯/窗族", size: 7.5, gap: 12 },
  ],
  E: [
    { t: "大模型双代理推理", size: 10.0, weight: 700, gap: 14 },
    { t: "Quick 建模 / Pro 独立监督", size: 7.8, gap: 12 },
  ],
  H: [
    { t: "文档、图纸参考集与索引", size: 10.0, weight: 700, gap: 14 },
    { t: "dwg_reference_set · cad_region · 标高", size: 7.6, gap: 12 },
  ],
  F: [
    { t: "统一结构化设计提案", size: 10.8, weight: 700, gap: 15 },
    { t: "30+ Typed MCP · 2048 构件自动分批", size: 7.8, gap: 12 },
  ],
  G: [
    { t: "建筑语义与构件依赖", size: 10.4, weight: 700, gap: 15 },
    { t: "分楼层配准 · Block / Group · 支承图", size: 7.6, gap: 12 },
  ],
  I: [
    { t: "参数、授权与预算校验", size: 10.4, weight: 700, gap: 14 },
    { t: "显式授权 · Token 预算 · 断点日志", size: 7.9, gap: 12 },
  ],
  J: [
    { t: "TOMO3D Rust KernelSession", size: 12.2, weight: 700, ls: 0.4, gap: 16 },
    { t: "外部宿主内核 · 只提案不写模", size: 8.2, gap: 12 },
  ],
  K: [
    { t: "精确几何与原生 PNG 预览", size: 10.6, weight: 700, gap: 14 },
    { t: "幽灵草案 · 原生多视角投影", size: 7.9, gap: 12 },
  ],
  L: [
    { t: "独立几何与双代理视觉验收", size: 10.4, weight: 700, gap: 14 },
    { t: "四层检查 · 同历史局改 · 失败保楼层", size: 7.5, gap: 12 },
  ],
  M: [
    { t: "用户确认与原子提交", size: 10.6, weight: 700, gap: 15 },
    { t: "修订锁 · 幂等提交 · 一次撤销", size: 7.9, gap: 12 },
  ],
  O: [
    { t: "可编辑参数与操作历史", size: 10.2, weight: 700, gap: 15 },
    { t: "保留人工覆盖 · 冷重开续编", size: 7.9, gap: 12 },
  ],
  N: [
    { t: "增量视口、图纸与基准回执", size: 9.8, weight: 700, gap: 15 },
    { t: "局部刷新 · TOMO-AgentBench", size: 7.8, gap: 12 },
  ],
  legendTitle: "图例说明",
  leg1: "核心模块 / 执行锚点",
  leg2: "输入 / 推理 / 证据 / 历史",
  legRed: "门禁执行 / 验收 / 原子提交",
  leg3: "主干指令与参数回写",
  leg4: "反馈回路与证据读取",
  footer: "TOMOAI · 顶层架构设计 v0.4 · github.com/mikidaren/TOMOAI",
};

const en = {
  font: FONT_EN,
  ariaLabel: "TOMOAI System Architecture Diagram",
  title: "TOMOAI · SYSTEM ARCHITECTURE",
  subtitle: "AI-NATIVE ARCHITECTURAL PLANNING & EXACT MODELING · PURE-RUST CORE · 15-NODE CLOSED LOOP (v0.4)",
  badge: "ARCHITECTURE v0.4",
  lblFix: "LOCAL FIX / REVISE",
  lblFixW: 108,
  lblDec: "ASK / DECISION",
  lblDecW: 96,
  lblPass: "PASS",
  lblPassW: 52,
  A: [
    { t: "USER INPUT & LOCAL EVIDENCE", size: 9.6, weight: 700, gap: 15 },
    { t: "NL Wish · Selection · DWG / DXF / PDF / Photos", size: 7.8, gap: 12 },
  ],
  B: [
    { t: "INTENT & TASK ROUTING", size: 9.0, weight: 700, ls: 0.2, gap: 14 },
    { t: "ask · desktop-session · Quick / Pro", size: 7.4, gap: 12 },
  ],
  C: [
    { t: "LOCAL DETERMINISTIC PLAN", size: 8.1, weight: 700, ls: 0.1, gap: 14 },
    { t: "Array · Move · Opening · Grid", size: 7.4, gap: 12 },
  ],
  D: [
    { t: "KNOWLEDGE & MODEL SKILLS", size: 8.0, weight: 700, ls: 0.08, gap: 14 },
    { t: "568 Cards · 3 Skills · Stair/Window", size: 7.1, gap: 12 },
  ],
  E: [
    { t: "LLM DUAL-AGENT REASONING", size: 8.0, weight: 700, ls: 0.08, gap: 14 },
    { t: "Quick Builder / Pro Supervisor", size: 7.4, gap: 12 },
  ],
  H: [
    { t: "DOC, REFERENCE SET & INDEX", size: 8.4, weight: 700, ls: 0.12, gap: 14 },
    { t: "dwg_reference_set · cad_region · Level", size: 7.1, gap: 12 },
  ],
  F: [
    { t: "STRUCTURED DESIGN PROPOSALS", size: 9.0, weight: 700, ls: 0.18, gap: 15 },
    { t: "30+ Typed MCP · 2048-Part Batching", size: 7.4, gap: 12 },
  ],
  G: [
    { t: "ARCH SEMANTICS & RELATIONS", size: 8.6, weight: 700, ls: 0.15, gap: 15 },
    { t: "Floor Reg · Block / Group · Support", size: 7.3, gap: 12 },
  ],
  I: [
    { t: "PARAM, CONSENT & BUDGET GATE", size: 8.6, weight: 700, ls: 0.12, gap: 14 },
    { t: "Consent · Token Cap · Crash Log", size: 7.6, gap: 12 },
  ],
  J: [
    { t: "TOMO3D RUST KERNELSESSION", size: 10.6, weight: 700, ls: 0.35, gap: 16 },
    { t: "Host Kernel · Propose Only", size: 7.9, gap: 12 },
  ],
  K: [
    { t: "EXACT GEOMETRY & PNG PREVIEW", size: 8.8, weight: 700, ls: 0.15, gap: 14 },
    { t: "Ghost Draft · Native PNG", size: 7.6, gap: 12 },
  ],
  L: [
    { t: "INDEPENDENT GEOMETRY & VISUAL QA", size: 8.3, weight: 700, ls: 0.06, gap: 14 },
    { t: "4-Layer Check · Keep Good Floors", size: 7.3, gap: 12 },
  ],
  M: [
    { t: "USER CONFIRM & ATOMIC COMMIT", size: 8.6, weight: 700, ls: 0.12, gap: 15 },
    { t: "Revision Lock · 1-Step Undo", size: 7.6, gap: 12 },
  ],
  O: [
    { t: "EDITABLE PARAMS & HISTORY", size: 8.6, weight: 700, ls: 0.15, gap: 15 },
    { t: "Keep Manual Edits · Cold Reopen", size: 7.6, gap: 12 },
  ],
  N: [
    { t: "INCREMENTAL VIEW & BENCH", size: 8.4, weight: 700, ls: 0.12, gap: 15 },
    { t: "Local Refresh · AgentBench", size: 7.6, gap: 12 },
  ],
  legendTitle: "NOTATION",
  leg1: "Core Module / Anchor",
  leg2: "Input / LLM / Evidence / History",
  legRed: "Gate / Verify / Commit Spine",
  leg3: "Primary Command / Writeback",
  leg4: "Feedback / Context Read",
  footer: "TOMOAI · Top-Level Architecture v0.4 · github.com/mikidaren/TOMOAI",
};

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(scriptDir, "../docs/assets");
fs.mkdirSync(outDir, { recursive: true });
fs.writeFileSync(path.join(outDir, "architecture-zh.svg"), buildSvg(zh), "utf8");
fs.writeFileSync(path.join(outDir, "architecture-en.svg"), buildSvg(en), "utf8");
console.log("Regenerated upgraded 15-node architecture-zh.svg and architecture-en.svg in", outDir);
