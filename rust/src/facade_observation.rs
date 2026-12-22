//! Bounded rectified reference-image observation and isolated candidate.
//! A supplied planar calibration estimate is not calibrated photography.
//! Dark or saturated image regions are visual hypotheses, not verified windows.
use crate::{
    architectural_assembly::prepare_assembly,
    request::strict_json_bounded,
    roof_evidence::rectangles,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
#[path = "facade_columns.rs"]
mod columns;
#[path = "facade_detail.rs"]
mod detail;
#[path = "facade_special_band.rs"]
mod special_band;
pub const MAX_FACADE_BYTES: usize = 2 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    source_image_sha256: String,
    rgb_sha256: String,
    width: usize,
    height: usize,
    rgb_hex: String,
    calibration: Calibration,
    facade: Option<Facade>,
    dark_luma_max: u8,
    #[serde(default)]
    local_contrast_min: Option<u8>,
    #[serde(default)]
    periodic_grid: bool,
    #[serde(default)]
    include_repeated_hypotheses: bool,
    min_region_pixels: usize,
    column_observation: Option<ColumnObservation>,
    special_band: Option<special_band::Band>,
    #[serde(default)]
    expand_supported_color: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ColumnObservation {
    policy: String,
    rows_px: [usize; 2],
    columns_px: Vec<[usize; 3]>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Calibration {
    corners_px: [[f64; 2]; 4],
    rectified_width: usize,
    rectified_height: usize,
    basis: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facade {
    orientation: Orientation,
    origin_mm: [i64; 3],
    width_mm: i64,
    height_mm: i64,
    wall_depth_mm: i64,
    glass_inset_mm: i64,
    glass_thickness_mm: i64,
    horizontal_concept_mapping: Option<HorizontalMapping>,
    visual_detail_concept: Option<VisualDepthDetail>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VisualDepthDetail {
    policy: String,
    parapet_height_mm: i64,
    parapet_depth_mm: i64,
    web_mm: i64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HorizontalMapping {
    basis: String,
    active_end_px: usize,
    mapped_active_end_mm: i64,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Orientation {
    NegativeY,
    PositiveX,
}
#[derive(Serialize)]
struct Region {
    rect: [usize; 4],
    pixels: usize,
    color: Option<&'static str>,
    repeated_inferred: bool,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
pub(crate) fn homography(q: [[f64; 2]; 4], w: usize, h: usize) -> Result<[f64; 8]> {
    if q.iter().any(|p| {
        !p[0].is_finite()
            || !p[1].is_finite()
            || p[0] < 0.
            || p[1] < 0.
            || p[0] > (w - 1) as f64
            || p[1] > (h - 1) as f64
    }) {
        return Err(bad("calibration corner outside image"));
    }
    let cross = |i: usize| {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let c = q[(i + 2) % 4];
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
    };
    if (0..4).any(|i| cross(i) <= 1.) {
        return Err(bad(
            "convex ordered top-left, top-right, bottom-right, bottom-left calibration required",
        ));
    }
    let [a, b, c, d] = q;
    let (x1, y1) = (b[0] - c[0], b[1] - c[1]);
    let (x2, y2) = (d[0] - c[0], d[1] - c[1]);
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let den = x1 * y2 - x2 * y1;
    if den.abs() < 1e-8 {
        return Err(bad("singular calibration"));
    }
    let g = (sx * y2 - x2 * sy) / den;
    let h = (x1 * sy - sx * y1) / den;
    let m = [
        b[0] - a[0] + g * b[0],
        d[0] - a[0] + h * d[0],
        a[0],
        b[1] - a[1] + g * b[1],
        d[1] - a[1] + h * d[1],
        a[1],
        g,
        h,
    ];
    if m.iter().any(|x| !x.is_finite())
        || [1., 1. + g, 1. + h, 1. + g + h].iter().any(|d| *d < 1e-6)
    {
        return Err(bad("degenerate perspective transform"));
    }
    Ok(m)
}
fn color(rgb: [u8; 3]) -> Option<&'static str> {
    let [r, g, b] = rgb.map(i32::from);
    if r >= 100 && r - g > 30 && r - b > 25 {
        Some("red")
    } else if r >= 100 && g >= 95 && r.min(g) - b > 40 {
        Some("yellow")
    } else if b >= 85 && b - r > 25 && b - g > 15 {
        Some("blue")
    } else if g >= 85 && g - r > 25 && g - b > 15 {
        Some("green")
    } else {
        None
    }
}
fn weak_color(rgb: [u8; 3]) -> Option<&'static str> {
    let [r, g, b] = rgb.map(i32::from);
    if r >= 76 && r - g >= 22 && r - b >= 18 {
        Some("red")
    } else if r.min(g) >= 72 && r.min(g) - b >= 25 && (r - g).abs() <= 36 {
        Some("yellow")
    } else if b >= 75 && b - r >= 20 && b - g >= 12 {
        Some("blue")
    } else if g >= 72 && g - r >= 17 && g - b >= 14 {
        Some("green")
    } else {
        None
    }
}
fn bounds(cells: &[usize], w: usize) -> [usize; 4] {
    [
        cells.iter().map(|x| x % w).min().unwrap(),
        cells.iter().map(|x| x / w).min().unwrap(),
        cells.iter().map(|x| x % w + 1).max().unwrap(),
        cells.iter().map(|x| x / w + 1).max().unwrap(),
    ]
}
fn region_cells(mask: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; mask.len()];
    let mut regions = Vec::new();
    for i in 0..mask.len() {
        if !mask[i] || seen[i] {
            continue;
        }
        let mut q = VecDeque::from([i]);
        seen[i] = true;
        let mut cell = Vec::new();
        while let Some(k) = q.pop_front() {
            cell.push(k);
            let x = k % w;
            let y = k / w;
            for j in [
                if x > 0 { Some(k - 1) } else { None },
                if x + 1 < w { Some(k + 1) } else { None },
                if y > 0 { Some(k - w) } else { None },
                if y + 1 < h { Some(k + w) } else { None },
            ]
            .into_iter()
            .flatten()
            {
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    q.push_back(j);
                }
            }
        }
        regions.push(cell);
    }
    regions
}
/// Evidence-regularized grid mode: projected darkness identifies the active
/// zone and horizontal bands; horizontal edge autocorrelation estimates pitch.
/// Low local dark support is recorded as a repeated assumption, not observation.
fn regularized_regions(
    lum: &[u32],
    mask: &[bool],
    w: usize,
    h: usize,
) -> Result<(Vec<Region>, Value)> {
    let col = (0..w)
        .map(|x| (0..h).filter(|&y| mask[y * w + x]).count())
        .collect::<Vec<_>>();
    let sm = (0..w)
        .map(|x| {
            let a = x.saturating_sub(7);
            let b = (x + 8).min(w);
            col[a..b].iter().sum::<usize>() as f64 / ((b - a) * h) as f64
        })
        .collect::<Vec<_>>();
    let lo = sm
        .iter()
        .position(|x| *x > 0.15)
        .ok_or_else(|| bad("no supported facade zone"))?;
    let hi = sm.iter().rposition(|x| *x > 0.15).unwrap() + 1;
    let span = hi - lo;
    if span < 32 {
        return Err(bad("facade zone too short for period"));
    }
    let edge = (lo..hi - 1)
        .map(|x| {
            (0..h)
                .map(|y| lum[y * w + x].abs_diff(lum[y * w + x + 1]) as f64)
                .sum::<f64>()
                / h as f64
        })
        .collect::<Vec<_>>();
    let mut e = (0..edge.len())
        .map(|i| {
            let a = i.saturating_sub(1);
            let b = (i + 2).min(edge.len());
            edge[a..b].iter().sum::<f64>() / (b - a) as f64
        })
        .collect::<Vec<_>>();
    let mean = e.iter().sum::<f64>() / e.len() as f64;
    for v in &mut e {
        *v -= mean;
    }
    let start = (span / 60).max(6);
    let stop = (span * 2 / 5).min(e.len() - 1);
    let mut scores = Vec::new();
    for lag in start..=stop {
        let (mut dot, mut a, mut b) = (0., 0., 0.);
        for i in 0..e.len() - lag {
            dot += e[i] * e[i + lag];
            a += e[i] * e[i];
            b += e[i + lag] * e[i + lag];
        }
        scores.push((lag, if a * b > 0. { dot / (a * b).sqrt() } else { 0. }));
    }
    let (best, bscore) = scores
        .iter()
        .copied()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or_else(|| bad("period unavailable"))?;
    if bscore < 0.35 {
        return Err(bad("no stable repeated horizontal period"));
    }
    let mut pitch = best;
    // Prefer a supported fundamental compatible with the strongest harmonic.
    for (lag, s) in &scores {
        let m = (best as f64 / *lag as f64).round();
        if m >= 2. && (*lag as f64 * m - best as f64).abs() <= m * 1.5 && *s >= 0.75 * bscore {
            pitch = (best as f64 / m).round() as usize;
            break;
        }
    }
    if pitch < 6 {
        return Err(bad("invalid inferred period"));
    }
    let phase = (0..pitch)
        .max_by_key(|&p| {
            let mut sum = 0usize;
            let mut n = 0usize;
            for x in (lo + p..hi).step_by(pitch) {
                sum += h - col[x];
                n += 1;
            }
            if n == 0 {
                0
            } else {
                sum * 1000 / n
            }
        })
        .unwrap();
    let row = (0..h)
        .map(|y| (lo..hi).filter(|&x| mask[y * w + x]).count())
        .collect::<Vec<_>>();
    let mut bands = Vec::new();
    let mut y = 2usize;
    while y + 2 < h {
        let score = |i: usize| (row[i - 1] + row[i] + row[i + 1]) * 100 >= 42 * 3 * span;
        if !score(y) {
            y += 1;
            continue;
        }
        let top = y;
        while y + 2 < h && score(y) {
            y += 1;
        }
        if y - top >= 3 {
            bands.push((top, y));
        }
    }
    if bands.len() < 2 || bands.len() > 64 {
        return Err(bad("insufficient or ambiguous horizontal bands"));
    }
    let mut regions = Vec::new();
    let mut inferred = 0usize;
    let first = lo + phase;
    let margin = (pitch / 7).max(1);
    for (t, b) in &bands {
        // Preserve horizontal bands observed in aggregate, repeat regularized
        // cells over the detected active zone; partial terminal bays omitted.
        for x in (first..hi).step_by(pitch) {
            if x + pitch > hi || x + margin < 2 || x + pitch - margin > w - 2 {
                continue;
            }
            let l = x + margin;
            let rr = x + pitch - margin;
            let n = (*t..*b)
                .map(|y| (l..rr).filter(|&x| mask[y * w + x]).count())
                .sum::<usize>();
            let repeat = n * 100 < 30 * (rr - l) * (b - t);
            if repeat {
                inferred += 1;
            }
            regions.push(Region {
                rect: [l, *t, rr, *b],
                pixels: n,
                color: None,
                repeated_inferred: repeat,
            });
        }
    }
    if regions.is_empty() {
        return Err(bad("no repeat candidate"));
    }
    let summary = json!({"active_span_px":[lo,hi],"inferred_pitch_px":pitch,"best_harmonic_px":best,"correlation":bscore,"phase_px":phase,"horizontal_bands":bands,"repeated_inferred_regions":inferred,"not_measured_grid":true});
    Ok((regions, summary))
}
fn proposal_box(
    f: &Facade,
    r: [usize; 4],
    w: usize,
    h: usize,
    depth: i64,
    inset: i64,
    id: String,
    role: &str,
    appearance: &str,
) -> Result<Value> {
    let map = |i: usize, extent: i64, n: usize| (i as i64 * extent + (n as i64 / 2)) / n as i64;
    let map_x = |i: usize| {
        if let Some(g) = &f.horizontal_concept_mapping {
            if i <= g.active_end_px {
                map(i, g.mapped_active_end_mm, g.active_end_px)
            } else {
                g.mapped_active_end_mm
                    + map(
                        i - g.active_end_px,
                        f.width_mm - g.mapped_active_end_mm,
                        w - g.active_end_px,
                    )
            }
        } else {
            map(i, f.width_mm, w)
        }
    };
    let (l, rgt) = (map_x(r[0]), map_x(r[2]));
    let (bottom, top) = (map(h - r[3], f.height_mm, h), map(h - r[1], f.height_mm, h));
    if rgt <= l || top <= bottom {
        return Err(bad("calibrated feature collapsed on millimetre grid"));
    }
    let [x, y, z] = f.origin_mm;
    let (o, s) = match f.orientation {
        Orientation::NegativeY => (
            [x + l, y + inset, z + bottom],
            [rgt - l, depth, top - bottom],
        ),
        Orientation::PositiveX => (
            [x - inset - depth, y + l, z + bottom],
            [depth, rgt - l, top - bottom],
        ),
    };
    Ok(
        json!({"key":id,"role":role,"origin_mm":o,"shape":{"kind":"box","size_mm":s},"repeats":[],"claims":["image-observation","facade-concept"],"appearance_hint":appearance}),
    )
}
pub fn review_facade(bytes: &[u8]) -> Result<Value> {
    review_facade_impl(bytes, false, false)
}
pub fn review_facade_with_detail(bytes: &[u8]) -> Result<Value> {
    review_facade_impl(bytes, true, false)
}
pub(crate) fn review_facade_pixels(bytes: &[u8]) -> Result<Value> {
    review_facade_impl(bytes, true, true)
}
fn review_facade_impl(bytes: &[u8], include_detail: bool, pixel_only: bool) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_FACADE_BYTES)
        .map_err(|_| bad("strict facade request required"))?;
    if !v.is_object()
        || !v["calibration"].is_object()
        || (pixel_only && v.get("facade").is_some())
        || (!pixel_only && !v["facade"].is_object())
    {
        return Err(bad("named facade request required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid facade request"))?;
    let n = r
        .width
        .checked_mul(r.height)
        .ok_or_else(|| bad("pixel overflow"))?;
    let c = &r.calibration;
    let w = c.rectified_width;
    let h = c.rectified_height;
    let pixels = w.checked_mul(h).ok_or_else(|| bad("rectified overflow"))?;
    let f = r.facade.as_ref();
    if r.schema
        != if pixel_only {
            "tomoai.facade-pixel-observation/1"
        } else {
            "tomoai.facade-observation/1"
        }
        || !valid_hash(&r.source_image_sha256)
        || !valid_hash(&r.rgb_sha256)
        || !(2..=1024).contains(&r.width)
        || !(2..=1024).contains(&r.height)
        || n > 300_000
        || r.rgb_hex.len() != 6 * n
        || !(16..=1024).contains(&w)
        || !(16..=512).contains(&h)
        || pixels > 300_000
        || !matches!(
            c.basis.as_str(),
            "manual_image_plane_estimate"
                | "provider_image_plane_estimate"
                | "local_image_plane_estimate"
        )
        || !(20..=120).contains(&r.dark_luma_max)
        || r.local_contrast_min.is_some_and(|v| !(5..=40).contains(&v))
        || r.column_observation.as_ref().is_some_and(|c| {
            c.policy != "independent_dark_column_runs_visual_concept"
                || r.periodic_grid
                || r.local_contrast_min.is_some()
                || r.include_repeated_hypotheses
        })
        || r.special_band.as_ref().is_some_and(|_| {
            !r.periodic_grid
                || pixel_only
                || f.is_none_or(|p| {
                    !matches!(p.orientation, Orientation::NegativeY)
                        || p.visual_detail_concept.is_some()
                })
        })
        || (r.periodic_grid && r.local_contrast_min.is_some())
        || (r.include_repeated_hypotheses && !r.periodic_grid)
        || !(4..=1000).contains(&r.min_region_pixels)
        || f.is_some_and(|f| {
            [
                f.width_mm,
                f.height_mm,
                f.wall_depth_mm,
                f.glass_inset_mm,
                f.glass_thickness_mm,
            ]
            .iter()
            .any(|&n| !(1..=1_000_000).contains(&n))
                || f.glass_inset_mm < f.wall_depth_mm
                || f.origin_mm.iter().any(|n| n.unsigned_abs() > 100_000_000)
                || f.horizontal_concept_mapping.as_ref().is_some_and(|g| {
                    !matches!(f.orientation, Orientation::NegativeY)
                        || g.basis != "source_compatible_grid_concept_not_survey"
                        || g.active_end_px == 0
                        || g.active_end_px >= w
                        || g.mapped_active_end_mm <= 0
                        || g.mapped_active_end_mm >= f.width_mm
                })
                || f.visual_detail_concept.as_ref().is_some_and(|g| {
                    !matches!(f.orientation, Orientation::NegativeY)
                        || f.horizontal_concept_mapping.is_none()
                        || g.policy != "tallest_observed_band_concept_only"
                        || !(10..=1000).contains(&g.parapet_depth_mm)
                        || g.parapet_depth_mm >= f.wall_depth_mm
                        || !(10..=150).contains(&g.web_mm)
                        || g.parapet_height_mm <= g.web_mm * 2
                        || g.parapet_height_mm > 2500
                })
        })
    {
        return Err(bad("facade bounds, calibration or source policy invalid"));
    }
    let rgb = r
        .rgb_hex
        .as_bytes()
        .chunks_exact(2)
        .map(|b| Some(nibble(b[0])? * 16 + nibble(b[1])?))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("RGB hex invalid"))?;
    if hex(&rgb) != r.rgb_sha256 {
        return Err(bad("decoded RGB byte hash mismatch"));
    }
    let m = homography(c.corners_px, r.width, r.height)?;
    let mut mask = Vec::with_capacity(pixels);
    let mut colors = Vec::with_capacity(pixels);
    let mut weak_colors = Vec::with_capacity(pixels);
    let mut luminance = Vec::with_capacity(pixels);
    let mut source_idx = Vec::with_capacity(pixels);
    for row in 0..h {
        for col in 0..w {
            let (u, v) = ((col as f64 + 0.5) / w as f64, (row as f64 + 0.5) / h as f64);
            let d = m[6] * u + m[7] * v + 1.;
            let x = ((m[0] * u + m[1] * v + m[2]) / d).round();
            let y = ((m[3] * u + m[4] * v + m[5]) / d).round();
            if x < 0. || y < 0. || x >= r.width as f64 || y >= r.height as f64 {
                return Err(bad("rectification outside raster"));
            }
            let i = (y as usize * r.width + x as usize) * 3;
            let rgb = [rgb[i], rgb[i + 1], rgb[i + 2]];
            let lum =
                (u32::from(rgb[0]) * 54 + u32::from(rgb[1]) * 183 + u32::from(rgb[2]) * 19) / 256;
            let chroma = color(rgb);
            colors.push(chroma);
            weak_colors.push(weak_color(rgb));
            luminance.push(lum);
            source_idx.push((i / 3) as u32);
            mask.push(lum < u32::from(r.dark_luma_max) || chroma.is_some());
        }
    }
    // Local contrast improves across a perspective-distorted unevenly lit
    // reference. A bounded integral image, no threshold "retry until passes".
    if let Some(delta) = r.local_contrast_min {
        let stride = w + 1;
        let mut sum = vec![0u64; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row_sum = 0u64;
            for x in 0..w {
                row_sum += u64::from(luminance[y * w + x]);
                sum[(y + 1) * stride + x + 1] = row_sum + sum[y * stride + x + 1];
            }
        }
        for y in 0..h {
            for x in 0..w {
                let xl = x.saturating_sub(6);
                let xr = (x + 7).min(w);
                let yt = y.saturating_sub(5);
                let yb = (y + 6).min(h);
                let total = sum[yb * stride + xr] + sum[yt * stride + xl]
                    - sum[yt * stride + xr]
                    - sum[yb * stride + xl];
                let n = ((xr - xl) * (yb - yt)) as u64;
                let i = y * w + x;
                mask[i] = (luminance[i] < u32::from(r.dark_luma_max)
                    && (u64::from(luminance[i]) + u64::from(delta)) * n < total)
                    || colors[i].is_some();
            }
        }
    }
    let mut covered = vec![false; pixels];
    let mut regions = Vec::new();
    let mut refused = 0;
    for cells in region_cells(&mask, w, h) {
        let b = bounds(&cells, w);
        let [l, t, rr, bb] = b;
        let area = (rr - l) * (bb - t);
        if cells.len() < r.min_region_pixels
            || l < 2
            || t < 2
            || rr > w - 2
            || bb > h - 2
            || rr - l < 4
            || bb - t < 3
            || cells.len() * 100 < 45 * area
            || (rr - l) * 100 >= 35 * w
            || (bb - t) * 100 >= 25 * h
            || (t..bb).any(|y| (l..rr).any(|x| covered[y * w + x]))
        {
            refused += 1;
            continue;
        }
        for y in t..bb {
            for x in l..rr {
                covered[y * w + x] = true;
            }
        }
        let chroma = ["red", "yellow", "blue", "green"]
            .into_iter()
            .map(|k| (cells.iter().filter(|&&j| colors[j] == Some(k)).count(), k))
            .max();
        let hint = chroma.and_then(|(n, k)| (n * 5 >= cells.len()).then_some(k));
        regions.push(Region {
            rect: b,
            pixels: cells.len(),
            color: hint,
            repeated_inferred: false,
        });
    }
    let mut grid_summary = None;
    let mut omitted_repeated_regions = 0;
    if r.periodic_grid {
        let (pattern, summary) = regularized_regions(&luminance, &mask, w, h)?;
        regions = pattern;
        if !r.include_repeated_hypotheses {
            omitted_repeated_regions = regions.iter().filter(|o| o.repeated_inferred).count();
            regions.retain(|o| !o.repeated_inferred);
        }
        covered.fill(false);
        for o in &regions {
            for y in o.rect[1]..o.rect[3] {
                for x in o.rect[0]..o.rect[2] {
                    if std::mem::replace(&mut covered[y * w + x], true) {
                        return Err(bad("regularized openings overlap"));
                    }
                }
            }
        }
        grid_summary = Some(summary);
    }
    if let Some(c) = &r.column_observation {
        let rects = columns::observe_dark_column_rects(
            &luminance,
            &source_idx,
            r.width as u32,
            w,
            h,
            c.rows_px,
            &c.columns_px,
            u32::from(r.dark_luma_max),
        )
        .map_err(bad)?;
        covered.fill(false);
        regions.clear();
        for rect in rects {
            let [l, t, rr, b] = rect;
            let mut dark = 0;
            for y in t..b {
                for x in l..rr {
                    if std::mem::replace(&mut covered[y * w + x], true) {
                        return Err(bad("column openings overlap"));
                    }
                    if luminance[y * w + x] < u32::from(r.dark_luma_max) {
                        dark += 1;
                    }
                }
            }
            regions.push(Region {
                rect,
                pixels: dark,
                color: None,
                repeated_inferred: false,
            });
        }
    }
    let mut special_audit = None;
    if let Some(b) = &r.special_band {
        let mut audit = special_band::validate(b, &luminance, &source_idx, w, h).map_err(bad)?;
        let mut fragments = Vec::new();
        let mut affected = 0;
        let mut omitted = 0;
        for o in &regions {
            if special_band::intersection(o.rect, b.envelope).is_none() {
                fragments.push(Region {
                    rect: o.rect,
                    pixels: o.pixels,
                    color: o.color,
                    repeated_inferred: o.repeated_inferred,
                });
                continue;
            }
            affected += 1;
            for p in special_band::difference(o.rect, b.envelope) {
                let [l, t, rr, bb] = p;
                let d = (t..bb)
                    .flat_map(|y| (l..rr).map(move |x| y * w + x))
                    .filter(|&j| mask[j])
                    .count();
                if rr - l < 4 || bb - t < 3 || d * 100 < (rr - l) * (bb - t) * 45 {
                    omitted += 1;
                    continue;
                }
                fragments.push(Region {
                    rect: p,
                    pixels: d,
                    color: o.color,
                    repeated_inferred: o.repeated_inferred,
                });
            }
        }
        let first = fragments.len();
        for &p in &b.openings {
            let [l, t, rr, bb] = p;
            let d = (t..bb)
                .flat_map(|y| (l..rr).map(move |x| y * w + x))
                .filter(|&j| luminance[j] < b.dark_luma_max)
                .count();
            fragments.push(Region {
                rect: p,
                pixels: d,
                color: None,
                repeated_inferred: false,
            });
        }
        covered.fill(false);
        regions = fragments;
        for o in &regions {
            for y in o.rect[1]..o.rect[3] {
                for x in o.rect[0]..o.rect[2] {
                    if std::mem::replace(&mut covered[y * w + x], true) {
                        return Err(bad("exceptional strip geometry overlaps"));
                    }
                }
            }
        }
        audit["replaced_regular_regions"] = json!(affected);
        audit["omitted_small_or_unsupported_residuals"] = json!(omitted);
        audit["strip_pane_families"] = json!([
            format!("fa-pane-{first:04}"),
            format!("fa-pane-{:04}", first + 1)
        ]);
        special_audit = Some(audit);
    }
    let opaque = (0..pixels).filter(|&ix| !covered[ix]).collect::<Vec<_>>();
    let rect = rectangles(&opaque, w);
    let holes = covered.iter().filter(|&&x| x).count();
    if rect
        .iter()
        .map(|r| (r[2] - r[0]) * (r[3] - r[1]))
        .sum::<usize>()
        + holes
        != pixels
    {
        return Err(bad("facade coverage mismatch"));
    }
    // Chromatic inserts within admitted opening hypotheses, not paint
    // pasted over opaque surfaces.
    let mut color_regions: Vec<Region> = Vec::new();
    let mut expanded_color_evidence = Vec::new();
    let mut color_covered = vec![false; pixels];
    if pixel_only || f.is_some_and(|f| f.glass_inset_mm > f.wall_depth_mm) {
        for enhance in [false, true] {
            if enhance && !r.expand_supported_color {
                continue;
            }
            for hue in ["red", "yellow", "blue", "green"] {
                let color_mask = colors
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        (*k == Some(hue) || (enhance && weak_colors[i] == Some(hue))) && covered[i]
                    })
                    .collect::<Vec<_>>();
                for cells in region_cells(&color_mask, w, h) {
                    let b = bounds(&cells, w);
                    let [l, t, rr, bb] = b;
                    if cells.len() < 8
                        || rr - l < 2
                        || bb - t < 2
                        || cells.len() * 100 < 45 * (rr - l) * (bb - t)
                        || (t..bb).any(|y| {
                            (l..rr).any(|x| {
                                !covered[y * w + x] || (!enhance && color_covered[y * w + x])
                            })
                        })
                    {
                        continue;
                    }
                    if enhance {
                        use std::collections::BTreeSet;
                        let original = cells
                            .iter()
                            .map(|&j| source_idx[j])
                            .collect::<BTreeSet<_>>();
                        let core = cells
                            .iter()
                            .filter(|&&j| colors[j] == Some(hue))
                            .map(|&j| source_idx[j])
                            .collect::<BTreeSet<_>>();
                        let rows = original
                            .iter()
                            .map(|j| *j / r.width as u32)
                            .collect::<BTreeSet<_>>();
                        let cols = original
                            .iter()
                            .map(|j| *j % r.width as u32)
                            .collect::<BTreeSet<_>>();
                        if original.len() < 12
                            || core.len() < 3
                            || rows.len() < 3
                            || cols.len() < 3
                            || !regions.iter().any(|o| {
                                l >= o.rect[0]
                                    && t >= o.rect[1]
                                    && rr <= o.rect[2]
                                    && bb <= o.rect[3]
                            })
                        {
                            continue;
                        }
                        let overlaps = color_regions
                            .iter()
                            .enumerate()
                            .filter(|(_, o)| special_band::intersection(o.rect, b).is_some())
                            .map(|(i, _)| i)
                            .collect::<Vec<_>>();
                        if overlaps.iter().any(|&i| {
                            let o = &color_regions[i];
                            o.color != Some(hue)
                                || o.rect[0] < l
                                || o.rect[1] < t
                                || o.rect[2] > rr
                                || o.rect[3] > bb
                        }) {
                            continue;
                        }
                        if overlaps.len() == 1 && color_regions[overlaps[0]].rect == b {
                            continue;
                        }
                        for i in overlaps.iter().rev() {
                            color_regions.remove(*i);
                        }
                        expanded_color_evidence.push(json!({"rect":b,"color":hue,"unique_original_px":original.len(),"strict_core_original_px":core.len(),"replaced_contained_same_color_regions":overlaps.len()}));
                    }
                    for y in t..bb {
                        for x in l..rr {
                            color_covered[y * w + x] = true;
                        }
                    }
                    color_regions.push(Region {
                        rect: b,
                        pixels: cells.len(),
                        color: Some(hue),
                        repeated_inferred: false,
                    });
                }
            }
        }
    }
    let count = rect.len() + regions.len() + color_regions.len();
    let mut assembly = None;
    let mut detail_rows = Vec::new();
    if let Some(f) = f.filter(|_| !regions.is_empty() && count <= 1024) {
        let mut families = Vec::new();
        for (i, &b) in rect.iter().enumerate() {
            families.push(proposal_box(
                f,
                b,
                w,
                h,
                f.wall_depth_mm,
                0,
                format!("fa-wall-{i:04}"),
                "wall",
                "concrete",
            )?);
        }
        for (i, o) in regions.iter().enumerate() {
            let mut family = proposal_box(
                f,
                o.rect,
                w,
                h,
                f.glass_thickness_mm,
                f.glass_inset_mm,
                format!("fa-pane-{i:04}"),
                "glazing",
                "recessed_glazing",
            )?;
            if o.repeated_inferred {
                family["claims"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("repeat-inference"));
            }
            families.push(family);
        }
        if let Some(g) = &f.visual_detail_concept {
            // The previously admitted pixel regions determine the selected
            // band. Never claim historical rail dimensions or every window.
            let tallest = regions
                .iter()
                .filter(|o| !o.repeated_inferred)
                .map(|o| o.rect[3] - o.rect[1])
                .max()
                .ok_or_else(|| bad("no observed facade detail region"))?;
            let mut candidates = std::collections::BTreeMap::<(usize, usize), Vec<usize>>::new();
            for (i, o) in regions.iter().enumerate() {
                if !o.repeated_inferred && o.rect[3] - o.rect[1] == tallest {
                    candidates
                        .entry((o.rect[1], o.rect[3]))
                        .or_default()
                        .push(i);
                }
            }
            let chosen = candidates
                .into_iter()
                .max_by_key(|(bounds, c)| (c.len(), std::cmp::Reverse(*bounds)))
                .map(|(_, c)| c)
                .filter(|c| c.len() >= 3)
                .ok_or_else(|| bad("at least three observed tall-band regions required"))?;
            if count + 3 * chosen.len() > 1024 {
                return Err(bad("detail family exceeds facade component budget"));
            }
            for i in chosen {
                let key = format!("fa-pane-{i:04}");
                let pane = families
                    .iter()
                    .find(|v| v["key"] == key)
                    .ok_or_else(|| bad("detail pane missing"))?;
                let origin: [i64; 3] = serde_json::from_value(pane["origin_mm"].clone())
                    .map_err(|_| bad("detail pane origin"))?;
                let size: [i64; 3] = serde_json::from_value(pane["shape"]["size_mm"].clone())
                    .map_err(|_| bad("detail pane extent"))?;
                let [px, _, pz] = origin;
                let [pw, _, ph] = size;
                if pw < 3 * g.web_mm || ph <= 2 * g.parapet_height_mm {
                    return Err(bad(
                        "tall detail region cannot fit explicit concept parapet",
                    ));
                }
                let left = (pw - g.web_mm) / 2;
                let right = pw - left - g.web_mm;
                let mid_height = g.parapet_height_mm - 2 * g.web_mm;
                let [_, y, _] = f.origin_mm;
                let add = |id: String, o: [i64; 3], s: [i64; 3]| {
                    json!({"key":id,"role":"balcony_rail","origin_mm":o,
                    "shape":{"kind":"box","size_mm":s},"repeats":[],"claims":["image-observation","facade-concept"],"appearance_hint":"concrete"})
                };
                families.push(add(
                    format!("fa-detail-bottom-{i:04}"),
                    [px, y, pz],
                    [pw, g.parapet_depth_mm, g.web_mm],
                ));
                families.push(add(
                    format!("fa-detail-top-{i:04}"),
                    [px, y, pz + g.parapet_height_mm - g.web_mm],
                    [pw, g.parapet_depth_mm, g.web_mm],
                ));
                families.push(add(
                    format!("fa-detail-post-{i:04}"),
                    [px + left, y, pz + g.web_mm],
                    [g.web_mm, g.parapet_depth_mm, mid_height],
                ));
                detail_rows.push(json!({"pane_family":key,"region_index":i,"parapet_depth_mm":g.parapet_depth_mm,
                    "parapet_height_mm":g.parapet_height_mm,"web_mm":g.web_mm,"left_slot_width_mm":left,"right_slot_width_mm":right,
                    "lower_slot_z_mm":pz+g.web_mm,"upper_slot_z_mm":pz+g.parapet_height_mm-g.web_mm,
                    "appearance_and_dimensions_are_explicit_concept":true}));
            }
        }
        for (i, o) in color_regions.iter().enumerate() {
            let d = (f.glass_inset_mm - f.wall_depth_mm).min(125);
            families.push(proposal_box(
                f,
                o.rect,
                w,
                h,
                d,
                f.wall_depth_mm,
                format!("fa-color-{i:04}"),
                "color_panel",
                o.color.unwrap(),
            )?);
        }
        let req = json!({"schema":"tomoai.arch-assembly/2","coordinate_policy":"integer_mm_to_binary64_m","destination":"new_isolated_checkpoint","claims":[
   {"id":"image-observation","basis":"reference_image_estimate","reference":format!("Supplied RGB SHA256 {}",r.rgb_sha256),"statement":"Dark or saturated image regions from declared projective planar rectification; no semantic window recognition or survey."},
   {"id":"facade-concept","basis":"explicit_concept_assumption","reference":"Caller supplied facade width, height, recess and plane origin","statement":"Rectangular opening hypotheses lifted to exact component geometry; wall complement does not cover any selected opening. Depth and glazing are declared assumptions."},
   {"id":"repeat-inference","basis":"explicit_concept_assumption","reference":"Repeated facade rhythm derived from edge correlation and horizontal bands","statement":"Insufficient local support: regularized geometric cell is a repeated-layout hypothesis, not a directly observed window."}],"families":families});
        assembly = Some(prepare_assembly(req.to_string().as_bytes())?);
    }
    let mut report = json!({"schema":"tomoai.facade-observation-review/1","source_image_sha256":r.source_image_sha256,"rgb_sha256":r.rgb_sha256,"source_png_bytes_verified":false,"decoded_rgb_bytes_verified":true,
 "calibration":r.calibration,"dark_luma_max":r.dark_luma_max,"local_contrast_min":r.local_contrast_min,"periodic_grid_summary":grid_summary,"include_repeated_hypotheses":r.include_repeated_hypotheses,"omitted_repeated_regions":omitted_repeated_regions,"candidate_region_count":regions.len(),"observed_region_count":regions.iter().filter(|x|!x.repeated_inferred).count(),"rejected_region_count":refused,"candidate_opening_pixels":holes,"opaque_rectangles":rect.len(),"opaque_pixels":opaque.len(),"regions":regions,"color_regions":color_regions,
 "assembly":assembly,"assembly_state":if pixel_only{"evidence_only_pixel_scope"}else if count>1024{"evidence_only_component_cap"}else if count==rect.len(){"no_opening_candidate"}else{"candidate_only"},
 "execution_authorized":false,"actual_geometry_generated":false,"requires_user_confirmation":true,"image_regions_not_verified_windows":true});
    if let Some(c) = &r.column_observation {
        report["column_observation"] = json!({"policy":c.policy,"rows_px":c.rows_px,"columns_px":c.columns_px,"count":regions.len(),"threshold":r.dark_luma_max,"sensitivity_thresholds":[r.dark_luma_max-6,r.dark_luma_max+3],"all_regions_pixel_supported":true,"metric_width_height_not_certified":true});
    }
    if let Some(a) = special_audit {
        report["exceptional_horizontal_band"] = a;
    }
    if r.expand_supported_color {
        report["expanded_color_evidence"] = json!({"regions":expanded_color_evidence,"opening_mask_unchanged_by_weak_chroma":true,"not_a_measured_material_color":true});
    }
    if !detail_rows.is_empty() {
        report["concept_detail_rows"] = json!(detail_rows);
    }
    if let Some(g) = f.and_then(|f| f.horizontal_concept_mapping.as_ref()) {
        report["horizontal_concept_mapping"] = json!(g);
    }
    if pixel_only {
        report["plane_edge_evidence"] = detail::plane_edges(&rgb, [r.width, r.height], &m);
    }
    if include_detail {
        if regions.len() > 1024 {
            return Err(bad("detail region budget"));
        }
        let traces=regions.iter().enumerate().map(|(i,o)|{
            let [l,t,rgt,b]=o.rect;
            let tr=detail::observe(&rgb,[r.width,r.height],&m,[l as f64/w as f64,t as f64/h as f64,rgt as f64/w as f64,b as f64/h as f64],o.repeated_inferred);
            json!({"region_index":i,"pane_id":format!("fa-pane-{i:04}"),"rectified_rect":o.rect,"trace":tr})
        }).collect::<Vec<_>>();
        report["detail_evidence"] = json!({"schema":"tomoai.facade-horizontal-traces/1","source_rgb_sha256":r.rgb_sha256,
            "source_dimensions_px":[r.width,r.height],"coordinate_convention":"original_pixel_centers",
            "calibration":report["calibration"],"traces":traces,"unclassified_not_window_mullion_or_railing_measurement":true,
            "interpolation_not_resolution_enhancement":true,"can_generate_geometry":false});
    }
    Ok(report)
}

pub fn facade_schema() -> Value {
    fn closed(p: Value, optional: &[&str]) -> Value {
        let required = p
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !optional.contains(&k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":required,"additionalProperties":false})
    }
    let sha = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    let positive = json!({"type":"integer","minimum":1,"maximum":1000000});
    let corners = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}});
    let calibration = closed(
        json!({"corners_px":corners,"rectified_width":{"type":"integer","minimum":16,"maximum":1024},"rectified_height":{"type":"integer","minimum":16,"maximum":512},"basis":{"enum":["manual_image_plane_estimate","provider_image_plane_estimate","local_image_plane_estimate"]}}),
        &[],
    );
    let facade = closed(
        json!({"orientation":{"enum":["negative_y","positive_x"]},"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-100000000,"maximum":100000000}},"width_mm":positive,"height_mm":positive,"wall_depth_mm":positive,"glass_inset_mm":positive, "glass_thickness_mm":positive,"horizontal_concept_mapping":closed(json!({"basis":{"const":"source_compatible_grid_concept_not_survey"},"active_end_px":{"type":"integer","minimum":1,"maximum":1023}, "mapped_active_end_mm":positive}),&[]),"visual_detail_concept":closed(json!({"policy":{"const":"tallest_observed_band_concept_only"},"parapet_height_mm":positive,"parapet_depth_mm":positive,"web_mm":positive}),&[])}),
        &["horizontal_concept_mapping", "visual_detail_concept"],
    );
    closed(
        json!({"schema":{"const":"tomoai.facade-observation/1"},"source_image_sha256":sha,"rgb_sha256":sha,"width":{"type":"integer","minimum":2,"maximum":1024},"height":{"type":"integer","minimum":2,"maximum":1024},"rgb_hex":{"type":"string","maxLength":1800000,"pattern":"^[a-f0-9]+$"},"calibration":calibration,"facade":facade,"dark_luma_max":{"type":"integer","minimum":20,"maximum":120},"min_region_pixels":{"type":"integer","minimum":4,"maximum":1000},"local_contrast_min":{"type":"integer","minimum":5,"maximum":40},"periodic_grid":{"type":"boolean"},"include_repeated_hypotheses":{"type":"boolean"},"expand_supported_color":{"type":"boolean"},"special_band":closed(json!({"policy":{"const":"observed_exceptional_horizontal_strip_concept"},"envelope":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0,"maximum":1024}},"openings":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0,"maximum":1024}}},"dark_luma_max":{"type":"integer","minimum":30,"maximum":100}}),&[]),"column_observation":closed(json!({"policy":{"const":"independent_dark_column_runs_visual_concept"},"rows_px":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":512}},"columns_px":{"type":"array","minItems":1,"maxItems":32,"items":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":0,"maximum":1024}}}}),&[])}),
        &[
            "local_contrast_min",
            "periodic_grid",
            "include_repeated_hypotheses",
            "column_observation",
            "special_band",
            "expand_supported_color",
        ],
    )
}
