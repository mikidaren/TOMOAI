//! Conservative local two-plane facade calibration hypothesis. No trained
//! vision model and no inferred scale/identity. Only upright convex roofline
//! and strong shared bottom/vertical edge support are admitted.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const MAX_LOCAL_PLANE_BYTES: usize = 2 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    width: usize,
    height: usize,
    rgb_sha256: String,
    rgb_hex: String,
}
#[derive(Clone, Copy)]
struct Line {
    m: f64,
    b: f64,
    loss: f64,
    support: f64,
}
fn fit(points: &[(f64, f64)]) -> Option<Line> {
    if points.len() < 10 {
        return None;
    }
    let mut use_ = vec![true; points.len()];
    let (mut m, mut b) = (0., 0.);
    for _ in 0..4 {
        let (mut sx, mut sy, mut sxx, mut sxy, mut n) = (0., 0., 0., 0., 0.);
        for (&(x, y), u) in points.iter().zip(&use_) {
            if *u {
                sx += x;
                sy += y;
                sxx += x * x;
                sxy += x * y;
                n += 1.;
            }
        }
        let d = n * sxx - sx * sx;
        if n < points.len() as f64 * 0.45 || d <= 1. {
            return None;
        }
        m = (n * sxy - sx * sy) / d;
        b = (sy - m * sx) / n;
        let errors = points
            .iter()
            .map(|&(x, y)| (y - (m * x + b)).abs())
            .collect::<Vec<_>>();
        let mut sorted = errors.clone();
        sorted.sort_by(f64::total_cmp);
        let t = 3f64.max(sorted[sorted.len() * 65 / 100] * 2.);
        for (u, e) in use_.iter_mut().zip(errors) {
            *u = e < t;
        }
    }
    let errors = points.iter().map(|&(x, y)| (y - (m * x + b)).abs());
    let loss = errors.clone().map(|e| e.min(12.)).sum::<f64>();
    let support = errors.filter(|e| *e <= 4.).count() as f64 / points.len() as f64;
    Some(Line {
        m,
        b,
        loss,
        support,
    })
}
fn incomplete(reason: &str) -> Value {
    json!({"schema":"tomoai.local-facade-plane-review/1","state":"needs_evidence","reason":reason,"actual_model_calls":0,"execution_authorized":false})
}
fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
pub fn estimate_planes(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_LOCAL_PLANE_BYTES)
        .map_err(|_| bad("strict local facade image required"))?;
    if !v.is_object() {
        return Err(bad("named image required"));
    }
    let p: Input = serde_json::from_value(v).map_err(|_| bad("invalid local facade image"))?;
    let (w, h) = (p.width, p.height);
    if p.schema != "tomoai.local-facade-plane-image/1"
        || !(80..=1024).contains(&w)
        || !(80..=1024).contains(&h)
        || w * h > 300000
        || p.rgb_hex.len() != w * h * 6
    {
        return Err(bad("image bounds"));
    }
    let rgb = p
        .rgb_hex
        .as_bytes()
        .chunks_exact(2)
        .map(|b| Some(nibble(b[0])? * 16 + nibble(b[1])?))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("RGB hex"))?;
    if hash(&rgb) != p.rgb_sha256 {
        return Err(bad("RGB SHA mismatch"));
    }
    let g = rgb
        .chunks_exact(3)
        .map(|a| 0.299 * f64::from(a[0]) + 0.587 * f64::from(a[1]) + 0.114 * f64::from(a[2]))
        .collect::<Vec<_>>();
    let grey = |x: usize, y: usize| g[y * w + x];
    let mut sky = g[..w * (h / 12)].to_vec();
    sky.sort_by(f64::total_cmp);
    let bg = sky[sky.len() / 2];
    if bg < 155. {
        return Ok(incomplete("bright-background hypothesis not supported"));
    }
    let threshold = (bg - 45.).min(150.);
    let valid = (0..w)
        .map(|x| (0..h).filter(|&y| grey(x, y) < threshold).count() >= h * 18 / 100)
        .collect::<Vec<_>>();
    let mut runs = Vec::new();
    let mut start = None;
    for x in 0..=w {
        if x < w && valid[x] {
            if start.is_none() {
                start = Some(x)
            }
        } else if let Some(l) = start.take() {
            runs.push((l, x - 1));
        }
    }
    runs.sort_by_key(|&(l, r)| std::cmp::Reverse(r - l));
    let Some(&(l, r)) = runs.first() else {
        return Ok(incomplete("no dark foreground span"));
    };
    if r - l < w / 4
        || r - l > w * 95 / 100
        || l < 2
        || r >= w - 2
        || runs.get(1).is_some_and(|&(a, b)| b - a > (r - l) / 4)
    {
        return Ok(incomplete("foreground span ambiguous"));
    }
    let margin = (w / 75).max(3);
    let points = ((l + margin)..=(r - margin))
        .filter_map(|x| {
            (0..h)
                .find(|&y| grey(x, y) < threshold)
                .map(|y| (x as f64, y as f64))
        })
        .collect::<Vec<_>>();
    if points.len() < 40 {
        return Ok(incomplete("too few roof silhouette columns"));
    }
    let mut best: Option<(Line, Line, f64, f64)> = None;
    for split in (points.len() * 15 / 100..points.len() * 85 / 100).step_by(2) {
        if let (Some(a), Some(b)) = (fit(&points[..split]), fit(&points[split..])) {
            if a.m >= -0.03
                || b.m <= 0.03
                || a.m.abs() > 2.
                || b.m.abs() > 2.
                || a.support < 0.65
                || b.support < 0.65
            {
                continue;
            }
            let cross = (b.b - a.b) / (a.m - b.m);
            if (cross - points[split].0).abs() > w as f64 * 0.03
                || cross < l as f64 + (r - l) as f64 * 0.12
                || cross > r as f64 - (r - l) as f64 * 0.12
            {
                continue;
            }
            let loss = a.loss + b.loss;
            if best.is_none_or(|(_, _, _, v)| loss < v) {
                best = Some((a, b, cross, loss))
            }
        }
    }
    let Some((a, b, mid, loss)) = best else {
        return Ok(incomplete("no supported two-plane roof ridge"));
    };
    if loss / points.len() as f64 > 5. {
        return Ok(incomplete("roof fit residual too high"));
    }
    let top = [
        (l as f64, a.m * l as f64 + a.b),
        (mid, a.m * mid + a.b),
        (r as f64, b.m * r as f64 + b.b),
    ];
    let high = top.iter().map(|p| p.1).fold(0., f64::max);
    if top.iter().any(|p| p.1 < 2. || p.1 >= h as f64 - 2.) {
        return Ok(incomplete("roof near image boundary"));
    }
    // Bottom band is a shared near-horizontal visual edge, not an inferred ground.
    let mut candidate = None;
    let mut bottom_scores = Vec::new();
    let y0 = (high + h as f64 * 0.12).ceil() as usize;
    let y1 = h * 86 / 100;
    for y in y0..y1 {
        let mut n = 0;
        let mut sum = 0.;
        for x in l + margin..r - margin {
            let d = (grey(x, y + 1) - grey(x, y - 1)).abs() / 2.;
            if d > 15. {
                n += 1;
            }
            sum += d;
        }
        let score = (n, sum);
        bottom_scores.push((y, n));
        if candidate.is_none_or(|(_, a, b)| n > a || n == a && sum > b) {
            candidate = Some((y, score.0, score.1));
        }
    }
    let Some((bottom, n, _)) = candidate else {
        return Ok(incomplete("no shared bottom edge"));
    };
    if n as f64 / ((r - l - 2 * margin) as f64) < 0.72 {
        return Ok(incomplete("weak bottom edge"));
    }
    if bottom_scores
        .iter()
        .any(|&(y, other)| y.abs_diff(bottom) > h / 20 && other * 10 >= n * 9)
    {
        return Ok(incomplete("competing bottom bands"));
    }
    let mut fitted = Vec::new();
    let max_top = (w / 80).clamp(3, 12) as i32;
    let max_bottom = (w / 32).clamp(8, 28) as i32;
    for &(x, y) in &top {
        let yl = (y + h as f64 * 0.025).ceil() as usize;
        let yh = bottom.saturating_sub(h / 35);
        if yh <= yl + 10 {
            return Ok(incomplete("short vertical seam"));
        }
        let mut best = None;
        for dt in -max_top..=max_top {
            for db in -max_bottom..=max_bottom {
                let mut n = 0;
                let mut sum = 0.;
                let mut valid = true;
                for yy in yl..yh {
                    let xx =
                        (x + dt as f64 + (db - dt) as f64 * (yy as f64 - y) / (bottom as f64 - y))
                            .round() as i32;
                    if xx < 1 || xx >= w as i32 - 1 {
                        valid = false;
                        break;
                    }
                    let d = (grey(xx as usize + 1, yy) - grey(xx as usize - 1, yy)).abs() / 2.;
                    if d > 12. {
                        n += 1;
                    }
                    sum += d;
                }
                if valid && best.is_none_or(|(_, _, nn, ss)| n > nn || n == nn && sum > ss) {
                    best = Some((dt, db, n, sum));
                }
            }
        }
        let Some((dt, db, n, _)) = best else {
            return Ok(incomplete("missing seam"));
        };
        let support = n as f64 / (yh - yl) as f64;
        if support < 0.5 {
            return Ok(incomplete("weak side or common seam"));
        }
        let xt = x + dt as f64;
        let xb = x + db as f64;
        fitted.push(([xt, y], [xb, bottom as f64], support));
    }
    if !(fitted[0].0[0] + 8. < fitted[1].0[0]
        && fitted[1].0[0] + 8. < fitted[2].0[0]
        && fitted[0].1[0] + 8. < fitted[1].1[0]
        && fitted[1].1[0] + 8. < fitted[2].1[0])
    {
        return Ok(incomplete("crossing seams"));
    }
    let planes = [
        [fitted[0].0, fitted[1].0, fitted[1].1, fitted[0].1],
        [fitted[1].0, fitted[2].0, fitted[2].1, fitted[1].1],
    ];
    for q in planes {
        if q.iter()
            .any(|p| p[0] < 0. || p[0] > w as f64 - 1. || p[1] < 0. || p[1] > h as f64 - 1.)
            || (0..4).any(|i| {
                let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
                (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) <= 1.
            })
        {
            return Ok(incomplete("nonconvex or out of frame candidate"));
        }
    }
    Ok(
        json!({"schema":"tomoai.local-facade-plane-review/1","state":"candidate_only","rgb_sha256":p.rgb_sha256,"planes":[{"side":"screen_left","corners_px":[fitted[0].0,fitted[1].0,fitted[1].1,fitted[0].1]},{"side":"screen_right","corners_px":[fitted[1].0,fitted[2].0,fitted[2].1,fitted[1].1]}],"roof_support":[a.support,b.support],"bottom_edge_support":n as f64/(r-l-2*margin)as f64,"vertical_edge_support":fitted.iter().map(|v|v.2).collect::<Vec<_>>(),"actual_model_calls":0,"execution_authorized":false,"scale_or_identity_verified":false,"pixel_uncertainty_certified":false,"requires_review_before_use":true}),
    )
}
