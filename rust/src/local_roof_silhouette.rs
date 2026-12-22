//! Local visible roof silhouette hypotheses from the same two-plane image.
//! No depth, actual height, material, date, or hidden roof inferred.
use crate::{
    local_facade_planes::estimate_planes,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
pub const MAX_ROOF_SILHOUETTE_BYTES: usize = 2 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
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
fn nib(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
fn corners(v: &Value) -> Result<[[f64; 2]; 4]> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| bad("roof plane corners"))?;
    let mut out = [[0.; 2]; 4];
    for i in 0..4 {
        for j in 0..2 {
            out[i][j] = a[i][j]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad("roof plane corner"))?;
        }
    }
    Ok(out)
}
fn homography(q: [[f64; 2]; 4]) -> Option<[f64; 8]> {
    let [a, b, c, d] = q;
    let (x1, y1) = (b[0] - c[0], b[1] - c[1]);
    let (x2, y2) = (d[0] - c[0], d[1] - c[1]);
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let den = x1 * y2 - x2 * y1;
    if den.abs() < 1e-9 {
        return None;
    }
    let g = (sx * y2 - x2 * sy) / den;
    let h = (x1 * sy - sx * y1) / den;
    Some([
        b[0] - a[0] + g * b[0],
        d[0] - a[0] + h * d[0],
        a[0],
        b[1] - a[1] + g * b[1],
        d[1] - a[1] + h * d[1],
        a[1],
        g,
        h,
    ])
}
fn inverse(m: [f64; 8], x: f64, y: f64) -> Option<[f64; 2]> {
    let (a, b, c, d) = (
        m[0] - x * m[6],
        m[1] - x * m[7],
        m[3] - y * m[6],
        m[4] - y * m[7],
    );
    let (z, w) = (x - m[2], y - m[5]);
    let den = a * d - b * c;
    if den.abs() < 1e-8 {
        return None;
    }
    let u = (z * d - b * w) / den;
    let v = (a * w - z * c) / den;
    if u.is_finite() && v.is_finite() {
        Some([u, v])
    } else {
        None
    }
}
fn ridge(q: [[f64; 2]; 3], x: usize) -> Option<(usize, f64)> {
    let xx = x as f64;
    let i = if xx <= q[1][0] { 0 } else { 1 };
    let a = q[i];
    let b = q[i + 1];
    if xx < a[0] || xx > b[0] || b[0] - a[0] < 3. {
        return None;
    }
    Some((i, a[1] + (b[1] - a[1]) * (xx - a[0]) / (b[0] - a[0])))
}
#[derive(Clone)]
struct Group {
    side: usize,
    bb: [usize; 4],
    pixels: Vec<usize>,
    excess95: f64,
    excess_max: f64,
    support: f64,
}
fn components(
    rgb: &[u8],
    w: usize,
    h: usize,
    line: [[f64; 2]; 3],
    threshold: u8,
    shift: f64,
) -> Option<(Vec<Group>, usize)> {
    let band = (w * 23 / 1000).clamp(3, 32);
    let pad = (h as f64 * 0.008).ceil().max(2.);
    let opening = ((w as f64 * 0.006).ceil() as usize).max(3) | 1;
    let mut mask = vec![false; w * h];
    let mut thin = 0usize;
    for y in 0..h {
        let within =
            (0..w).any(|x| ridge(line, x).is_some_and(|(_, r)| (y as f64) < r + shift - pad));
        if !within {
            continue;
        }
        let mut med = [[0u8; 3]; 2];
        for (side, row) in med.iter_mut().enumerate() {
            for ch in 0..3 {
                let mut xs = (0..band)
                    .map(|n| {
                        let x = if side == 0 { n } else { w - 1 - n };
                        rgb[(y * w + x) * 3 + ch]
                    })
                    .collect::<Vec<_>>();
                xs.sort_unstable();
                row[ch] = xs[xs.len() / 2];
            }
        }
        if (0..3).any(|c| med[0][c].abs_diff(med[1][c]) > 36) {
            continue;
        }
        let background = [
            ((med[0][0] as u16 + med[1][0] as u16) / 2) as u8,
            ((med[0][1] as u16 + med[1][1] as u16) / 2) as u8,
            ((med[0][2] as u16 + med[1][2] as u16) / 2) as u8,
        ];
        let row = (0..w)
            .map(|x| {
                (0..3)
                    .map(|c| rgb[(y * w + x) * 3 + c].abs_diff(background[c]))
                    .max()
                    .unwrap()
                    >= threshold
            })
            .collect::<Vec<_>>();
        let mut start = None;
        for x in 0..=w {
            if x < w && row[x] {
                if start.is_none() {
                    start = Some(x)
                }
            } else if let Some(l) = start.take() {
                if x - l >= opening {
                    for xx in l..x {
                        if ridge(line, xx).is_some_and(|(_, r)| (y as f64) < r + shift - pad) {
                            mask[y * w + xx] = true
                        }
                    }
                } else {
                    thin += (l..x)
                        .filter(|&xx| {
                            ridge(line, xx).is_some_and(|(_, r)| (y as f64) < r + shift - pad)
                        })
                        .count();
                }
            }
        }
    }
    let mut seen = vec![false; w * h];
    let mut groups = Vec::new();
    for i in 0..mask.len() {
        if !mask[i] || seen[i] {
            continue;
        }
        let mut queue = VecDeque::from([i]);
        seen[i] = true;
        let mut pix = Vec::new();
        let mut lo = [w, h];
        let mut hi = [0, 0];
        while let Some(j) = queue.pop_front() {
            pix.push(j);
            let (x, y) = (j % w, j / w);
            lo[0] = lo[0].min(x);
            lo[1] = lo[1].min(y);
            hi[0] = hi[0].max(x);
            hi[1] = hi[1].max(y);
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let k = yy * w + xx;
                    if mask[k] && !seen[k] {
                        seen[k] = true;
                        queue.push_back(k);
                    }
                }
            }
        }
        if pix.len() < (w * h * 22 / 100000).max(12) || hi[0] - lo[0] + 1 < (w * 8 / 1000).max(3) {
            continue;
        }
        if lo[1] < 2 || hi[0] >= w - 2 || lo[0] < 2 {
            return None;
        }
        let side = ridge(line, (lo[0] + hi[0]) / 2)?.0;
        if pix
            .iter()
            .any(|j| ridge(line, j % w).is_none_or(|(i, _)| i != side))
        {
            return None;
        }
        let mut spans = vec![false; hi[0] - lo[0] + 1];
        let mut excess = Vec::new();
        for &j in &pix {
            let (x, y) = (j % w, j / w);
            let d = ridge(line, x)?.1 + shift - y as f64;
            if d <= pad * 2. + 1. {
                spans[x - lo[0]] = true
            }
            excess.push(d);
        }
        let support = spans.iter().filter(|x| **x).count() as f64 / spans.len() as f64;
        if support < 0.5 {
            continue;
        }
        excess.sort_by(f64::total_cmp);
        let max = *excess.last()?;
        let p95 = excess[(excess.len() - 1) * 95 / 100];
        groups.push(Group {
            side,
            bb: [lo[0], lo[1], hi[0], hi[1]],
            pixels: pix,
            excess95: p95,
            excess_max: max,
            support,
        });
    }
    groups.sort_by_key(|g| (g.side, g.bb[0], g.bb[1]));
    Some((groups, thin))
}
fn incomplete(reason: &str, planes: Value) -> Value {
    json!({"schema":"tomoai.local-roof-silhouette-review/1","state":"needs_evidence","reason":reason,"plane_review":planes,"actual_model_calls":0,"execution_authorized":false})
}
pub fn review_roof_silhouette(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ROOF_SILHOUETTE_BYTES)
        .map_err(|_| bad("strict roof image"))?;
    if !v.is_object() {
        return Err(bad("named roof image"));
    }
    let r: Input = serde_json::from_value(v).map_err(|_| bad("invalid roof silhouette input"))?;
    if r.schema != "tomoai.local-roof-silhouette-image/1" {
        return Err(bad("roof silhouette schema"));
    }
    let input = json!({"schema":"tomoai.local-facade-plane-image/1","width":r.width,"height":r.height,"rgb_sha256":r.rgb_sha256,"rgb_hex":r.rgb_hex});
    let planes = estimate_planes(input.to_string().as_bytes())?;
    if planes["state"] != "candidate_only" {
        return Ok(incomplete("base facade planes not supported", planes));
    }
    let q = [
        corners(&planes["planes"][0]["corners_px"])?,
        corners(&planes["planes"][1]["corners_px"])?,
    ];
    if q[0][1] != q[1][0] {
        return Err(bad("shared roof ridge mismatch"));
    }
    let line = [q[0][0], q[0][1], q[1][1]];
    let rgb = r
        .rgb_hex
        .as_bytes()
        .chunks_exact(2)
        .map(|b| Some(nib(b[0])? * 16 + nib(b[1])?))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("invalid RGB"))?;
    let Some((base, thin)) = components(&rgb, r.width, r.height, line, 36, 0.) else {
        return Ok(incomplete("roof component geometry ambiguous", planes));
    };
    if base.is_empty() || base.len() > 32 {
        return Ok(incomplete("no bounded supported silhouette groups", planes));
    }
    let mut ranges = base
        .iter()
        .map(|g| [g.excess_max, g.excess_max])
        .collect::<Vec<_>>();
    for (threshold, shift) in [(30, 0.), (45, 0.), (36, -2.), (36, 2.)] {
        let Some((other, _)) = components(&rgb, r.width, r.height, line, threshold, shift) else {
            return Ok(incomplete("roof silhouette unstable", planes));
        };
        if other.len() != base.len() {
            return Ok(incomplete(
                "roof silhouette component count unstable",
                planes,
            ));
        }
        for (i, (a, b)) in base.iter().zip(other.iter()).enumerate() {
            if a.side != b.side
                || a.bb[0].abs_diff(b.bb[0]) > 4
                || a.bb[2].abs_diff(b.bb[2]) > 4
                || a.bb[1].abs_diff(b.bb[1]) > 4
            {
                return Ok(incomplete("roof silhouette spans unstable", planes));
            }
            ranges[i][0] = ranges[i][0].min(b.excess_max);
            ranges[i][1] = ranges[i][1].max(b.excess_max);
        }
    }
    let mut observations = Vec::new();
    for (i, g) in base.iter().enumerate() {
        let Some(m) = homography(q[g.side]) else {
            return Ok(incomplete("roof plane projection unavailable", planes));
        };
        let (mut u0, mut u1, mut v_max) = (1f64, 0f64, 0f64);
        for &j in &g.pixels {
            let Some([u, v]) = inverse(m, (j % r.width) as f64, (j / r.width) as f64) else {
                return Ok(incomplete("roof projection ambiguous", planes));
            };
            if !(-0.1..=1.1).contains(&u) || v > 0.03 || v < -0.5 {
                return Ok(incomplete(
                    "roof projection outside local visual chart",
                    planes,
                ));
            }
            u0 = u0.min(u);
            u1 = u1.max(u);
            v_max = v_max.max(-v);
        }
        if u1 <= u0 || v_max <= 0. {
            return Ok(incomplete("degenerate roof visual interval", planes));
        }
        observations.push(json!({"id":format!("roof-silhouette-{i:03}"),"side":if g.side==0{"screen_left"}else{"screen_right"},"pixel_bbox":g.bb,"pixel_count":g.pixels.len(),"base_connection_fraction":g.support,"visible_excess_px_p95":g.excess95,"visible_excess_px_interval":ranges[i],"projected_facade_u_interval":[u0,u1],"facade_plane_normalized_height_proxy":v_max,"depth":"unknown","physical_height_verified":false,"roof_object_identity_verified":false}));
    }
    Ok(
        json!({"schema":"tomoai.local-roof-silhouette-review/1","state":"visible_reference_candidates","rgb_sha256":r.rgb_sha256,"plane_review_sha256":Sha256::digest(planes.to_string().as_bytes()).iter().map(|b|format!("{b:02x}")).collect::<String>(),"observations":observations,"thin_pixels_not_modelled":thin,"hidden_roof_complete":false,"actual_model_calls":0,"depth_or_scale_certified":false,"execution_authorized":false,"requires_review_before_use":true,"mode":"visual_reference_only"}),
    )
}
