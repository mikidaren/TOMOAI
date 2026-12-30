"""Offline, script-free CAD2BIM diagnosis views. All geometry is in world mm."""

import math
import re
from collections import Counter, defaultdict
from html import escape

_STATES = {"match": "吻合", "fn": "漏建 FN", "fp": "多建或偏移 FP"}
_CSS = """
*{box-sizing:border-box}body{margin:0;background:#eff2f4;color:#162b37;font:14px/1.55 system-ui,sans-serif;font-variant-numeric:tabular-nums}
main{margin:auto;max-width:1180px;padding:22px}h1,h2,h3,p{margin:0 0 .5em}h1{font-size:24px}h2{font-size:20px}h3{font-size:15px;margin-top:16px}
header,article{padding:22px;background:white;border:1px solid #d9e1e5;margin-bottom:20px;overflow-wrap:anywhere}
header{border-top:4px solid #193544}small,summary,th{color:#456172}summary{cursor:pointer;padding:8px 0}
nav,.pair,.legend,.stats{display:flex;flex-wrap:wrap;gap:12px}nav a{color:#235777}.pair>section{flex:1 1 310px;min-width:0}
.stats{background:#f3f6f7;padding:12px;gap:12px 26px}.stats b{display:block;font-size:18px}
strong{font-size:22px;float:right;margin-left:12px}table{border-collapse:collapse;width:100%}th,td{padding:5px 8px;border-bottom:1px solid #dfe5e8;text-align:right}th:first-child,td:first-child{text-align:left}
.fn,.bad{color:#a52226}.match,.good{color:#12634a}.fp{color:#115eb3}.bad{font-weight:650}tr.bad{background:#fff4f1}
details{border-top:1px solid #dce4e8}svg{width:100%;height:clamp(220px,34vw,405px);display:block;background:#f8fafb}
svg path{stroke-width:1.4;fill-opacity:.35;stroke:currentColor;fill:currentColor;vector-effect:non-scaling-stroke}
svg .match{stroke-width:.8;fill-opacity:.15}svg .fp{stroke-dasharray:5 2}svg path:hover{stroke:#101822;stroke-width:3}
@media(max-width:600px){main,header,article{padding:10px}th,td{padding:4px;font-size:12px}}
@media print{main{padding:0}nav{display:none}article{break-before:page}svg,section{break-inside:avoid}}
"""


def _safe(value):
    return escape(" ".join(str(value).split()))


def _md(value):
    return re.sub(r"([\\`*_{}\[\]()#!|~])", r"\\\1", _safe(value))


def _num(value, signed=False):
    if value is None or not math.isfinite(value):
        return "—"
    return f"{value:+.2f}" if signed else f"{value:.2f}"


def _table(head, rows):
    return (
        "<table><thead><tr>"
        + "".join(f"<th>{v}</th>" for v in head)
        + "</tr></thead><tbody>"
        + "".join(
            f'<tr class="{tone}">'
            + "".join(f"<td>{_safe(c)}</td>" for c in cells)
            + "</tr>"
            for tone, cells in rows
        )
        + "</tbody></table>"
    )


def _plan(storey, parts, expanded):
    """Flip Y for SVG, keep a shared metric aspect ratio within each floor."""
    paths = defaultdict(list)
    lo_x = lo_y = math.inf
    hi_x = hi_y = -math.inf
    for part in parts:
        state = part["state"]
        points = part["outline"]
        if (
            state not in _STATES
            or len(points) < 2
            or not all(math.isfinite(x) and math.isfinite(y) for x, y in points)
        ):
            continue
        d = []
        for x, y in points:
            lo_x, hi_x = min(lo_x, x), max(hi_x, x)
            lo_y, hi_y = min(lo_y, -y), max(hi_y, -y)
            d.append(f"{x:.2f},{-y:.2f}")
        label = f"{_STATES[state]} · {_safe(part['kind'])} #{_safe(part['id'])}"
        paths[state].append(
            f'<path class="{state}" d="M{"L".join(d)}Z"><title>{label}</title></path>'
        )
    title = _safe(storey) or "未归层"
    if not paths:
        return f"<p>{title} · 无有效轮廓</p>"
    w, h = hi_x - lo_x, hi_y - lo_y
    pad = max(w, h, 1) * 0.04
    box = f"{lo_x - pad} {lo_y - pad} {w + 2 * pad} {h + 2 * pad}"
    legend = "".join(
        f'<span class="{k}">{v} {len(paths[k])}</span>' for k, v in _STATES.items()
    )
    body = "".join(path for key in _STATES for path in paths[key])
    skipped = len(parts) - sum(map(len, paths.values()))
    extra = f" · 无效轮廓 {skipped}" if skipped else ""
    return (
        f"<details{' open' if expanded else ''}><summary>{title} · {len(parts) - skipped} 个轮廓{extra}</summary>"
        f'<div class="legend">{legend}</div><svg xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{title} 差分图" viewBox="{box}">{body}</svg></details>'
    )


def _changes(changes, summary):
    ordered = sorted(
        (c for c in changes if c.get("delta") is not None), key=lambda c: c["delta"]
    )
    lines = []
    if not ordered:
        lines.append("<p>暂无可比较的上一版。</p>")
    for label, tone, items in (
        ("回归警报", "bad", [c for c in ordered if c["delta"] < 0]),
        ("提分 Top 5", "good", [c for c in reversed(ordered) if c["delta"] > 0][:5]),
    ):
        if items:
            text = " · ".join(f"{c['kind']} {_num(c['delta'], True)}" for c in items)
            lines.append(f'<p class="{tone}">{label}　{_safe(text)}</p>')
            summary.append(f"- {label}　{_md(text)}")

    def row(c):
        delta = c.get("delta")
        tone = "" if not delta else "good" if delta > 0 else "bad"
        return tone, (
            c["kind"],
            _num(c.get("previous")),
            _num(c.get("score")),
            _num(delta, True),
        )

    return "".join(lines) + _table(
        ("类别", "上一版", "本轮", "分差"), map(row, changes)
    )


def _alignment(info):
    if not info:
        return "暂无可用的配准数据"
    dx, dy = info.get("shift") or (None, None)
    conf = info.get("confidence")
    confidence = "—" if conf is None else f"{conf:.1%}"
    suffix = " · 有多解，请复核" if info.get("ambiguous") else ""
    return (
        f"ΔX {_num(dx, True)} mm · ΔY {_num(dy, True)} mm · 旋转 {_num(info.get('angle_deg'))}° · "
        f"{'镜像' if info.get('mirrored') else '无镜像'} · 支持 {info.get('support', 0)} · 置信度 {confidence}{suffix}"
    )


def _case(name, row, index, md):
    levels = row.get("levels", [])
    issues = row.get("issues", [])
    pairs = row.get("confusion", [])
    missing = row.get("missing", [])
    extra = row.get("extra", [])
    status = row.get("status", "—")
    score = _num(row.get("total"))
    alignment = _alignment(row.get("alignment"))
    md.extend(
        [
            "",
            f"## {_md(name)} · {score} / 100 · {_md(status)}",
            f"- 配准　{_md(alignment)}",
        ]
    )
    stats = (
        ("未配对参考", missing),
        ("未配对候选", extra),
        ("疑似错类", pairs),
        ("检查提示", issues),
    )
    md.append("- " + " · ".join(f"{label} {len(items)}" for label, items in stats))
    metrics = "".join(
        f"<span>{label}<b>{len(items)}</b></span>" for label, items in stats
    )
    output = [
        f'<article id="case-{index}"><strong>{score} / 100</strong><h2>{_safe(name)}</h2>',
        f'<p>{_safe(status)}</p><div class="stats">{metrics}</div>',
        f"<h3>候选相对参考 · 平面配准</h3><p>{_safe(alignment)}</p>",
        '<div class="pair"><section><h3>楼层标高偏差</h3>',
    ]
    if levels:
        output.append(
            _table(
                ("楼层", "中位 ΔZ / mm", "配对数"),
                [
                    (
                        "bad" if abs(level["dz_mm"]) >= 50 else "",
                        (level["storey"], _num(level["dz_mm"], True), level["count"]),
                    )
                    for level in levels
                ],
            )
        )
        top = sorted(levels, key=lambda level: -abs(level["dz_mm"]))[:5]
        md.append(
            "- 中位 ΔZ 最大绝对值　"
            + " · ".join(f"{_md(l['storey'])} {_num(l['dz_mm'], True)} mm" for l in top)
        )
    else:
        output.append("<p>无已配对楼层。</p>")
    output.extend(
        [
            "</section><section><h3>八类得分</h3>",
            _changes(row.get("changes", []), md),
            "</section></div>",
        ]
    )
    if pairs:
        output.append("<h3>几何近似重合 · 疑似错类</h3>")
        output.append(
            _table(
                ("楼层", "参考", "候选"),
                [
                    (
                        "",
                        (
                            p["storey"],
                            f"#{p['reference']} {p['expected']}",
                            f"#{p['candidate']} {p['actual']}",
                        ),
                    )
                    for p in pairs
                ],
            )
        )
        md.append(
            "- 疑似错类　"
            + " · ".join(
                f"{_md(p['storey'])} #{_md(p['reference'])} {_md(p['expected'])} → #{_md(p['candidate'])} {_md(p['actual'])}"
                for p in pairs[:5]
            )
        )
    for label, items in stats[:2]:
        if items:
            examples = " · ".join(
                f"{item['storey']} {item['kind']} #{item['id']} {item.get('name', '')}"
                for item in items[:5]
            )
            output.append(f"<h3>{label} · {len(items)} 件</h3><p>{_safe(examples)}</p>")
            md.append(f"- {label}示例　{_md(examples)}")
    if issues:
        output.append("<h3>合规与挂载检查</h3>")
        output.append(
            _table(
                ("代码", "等级", "实体", "说明"),
                [
                    (
                        "bad" if i.get("severity") == "error" else "",
                        (
                            i["code"],
                            i.get("severity", "—"),
                            i.get("id") or "—",
                            i["message"],
                        ),
                    )
                    for i in issues
                ],
            )
        )
        md.append(
            "- 检查提示　"
            + " · ".join(
                f"{_md(k)} × {v}"
                for k, v in Counter(i["code"] for i in issues).most_common(5)
            )
        )
    floors = defaultdict(list)
    for part in row.get("plan", []):
        floors[part["storey"]].append(part)
    if floors:
        output.append(
            "<h3>分层差分</h3><p>参考坐标系下，扣除配准与各层标高中位差后的构件水平凸包。轮廓为近似投影，合法拆并也可能产生提示。</p>"
        )
        output.extend(
            _plan(key, parts, j == 0) for j, (key, parts) in enumerate(floors.items())
        )
    return "".join(output) + "</article>"


def render(rows: dict[str, dict]) -> tuple[str, str]:
    title = "CAD2BIM · 三维差异诊断"
    note = "E1 原始得分未作配准或标高校正。偏差按候选相对参考报告，绝对值达到 50 mm 的楼层标红。"
    nav = "".join(
        f'<a href="#case-{i}">{_safe(name)}</a>' for i, name in enumerate(rows)
    )
    md = [f"# {title}", "", note]
    body = "".join(
        _case(name, row, i, md) for i, (name, row) in enumerate(rows.items())
    )
    html = f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{title}</title><style>{_CSS}</style></head>
<body><main><header><small>TOMOAI　/　{len(rows)} 题</small><h1>{title}</h1><p>{note}</p><nav>{nav}</nav></header>{body}</main></body></html>"""
    return html, "\n".join(md) + "\n"
