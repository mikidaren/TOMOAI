//! Pixel-limited, intentionally unclassified horizontal traces inside actual
//! candidate recesses. Never reconstructs missing pixels or semantic parts.
use serde::Serialize;
const GRID: usize = 31;
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    InsufficientSourcePixels,
    InapplicableRepeat,
    IndeterminateProjection,
    NoStableTrace,
    MultiplePeaks,
    SearchEdge,
    UnclassifiedHorizontalTrace,
}
#[derive(Debug, Serialize)]
pub(super) struct Trace {
    pub state: State,
    pub source_extent_px: Option<[f64; 2]>,
    pub row_interval_fraction: Option<[f64; 2]>,
    pub uv_interval: Option<[f64; 2]>,
    pub projected_probe_carrier_px: Option<[[f64; 2]; 2]>,
    pub best_support_counts: Option<[usize; 3]>,
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn at(m: &[f64; 8], u: f64, v: f64) -> Option<[f64; 2]> {
    let z = 1. + m[6] * u + m[7] * v;
    let p = [
        (m[0] * u + m[1] * v + m[2]) / z,
        (m[3] * u + m[4] * v + m[5]) / z,
    ];
    (z >= 1e-6 && z.is_finite() && p.iter().all(|x| x.is_finite())).then_some(p)
}
fn luma(rgb: &[u8], [w, h]: [usize; 2], [x, y]: [f64; 2]) -> Option<f64> {
    if !x.is_finite()
        || !y.is_finite()
        || x < 0.
        || y < 0.
        || x >= (w - 1) as f64
        || y >= (h - 1) as f64
    {
        return None;
    }
    let (i, j) = (x.floor() as usize, y.floor() as usize);
    let (u, v) = (x - i as f64, y - j as f64);
    let l = |a, b| {
        let o = (b * w + a) * 3;
        0.2126 * f64::from(rgb[o]) + 0.7152 * f64::from(rgb[o + 1]) + 0.0722 * f64::from(rgb[o + 2])
    };
    Some(
        (1. - v) * ((1. - u) * l(i, j) + u * l(i + 1, j))
            + v * ((1. - u) * l(i, j + 1) + u * l(i + 1, j + 1)),
    )
}
fn scan(
    rgb: &[u8],
    dim: [usize; 2],
    m: &[f64; 8],
    [u0, v0, u1, v1]: [f64; 4],
    v: f64,
) -> Option<[usize; 3]> {
    let (a, b) = (at(m, u0, v)?, at(m, u1, v)?);
    let len = distance(a, b);
    if len < 8. {
        return None;
    }
    let n = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    for v in [v0, v1] {
        let p = at(m, (u0 + u1) * 0.5, v)?;
        if ((mid[0] - p[0]) * n[0] + (mid[1] - p[1]) * n[1]).abs() < 2. {
            return None;
        }
    }
    // At all along-line samples, keep at least two original source pixels
    // from either projected window edge, not just at its midpoint.
    let min_margin = 0.12_f64.max(2.0 / len);
    if min_margin >= 0.5 {
        return None;
    }
    let width = 1.0 - 2.0 * min_margin;
    let count = ((width * len).floor() as usize + 1).min(21);
    if count < 5 {
        return None;
    }
    let mut hit = [0, 0, count];
    for i in 0..count {
        let t = min_margin + width * i as f64 / (count - 1) as f64;
        // Projective u position differs from linear screen t. Use screen
        // carrier for equal original-pixel spacing, and actual edge geometry
        // for side margins along the probe normal.
        let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        for edge in [v0, v1] {
            // Conservative if projection severely skews the edge: check signed
            // line distance using the whole projected edge below.
            let ea = at(m, u0, edge)?;
            let eb = at(m, u1, edge)?;
            let d = distance(ea, eb);
            if d < 1.
                || ((eb[0] - ea[0]) * (p[1] - ea[1]) - (eb[1] - ea[1]) * (p[0] - ea[0])).abs() / d
                    < 2.
            {
                return None;
            }
        }
        let c = luma(rgb, dim, p)?;
        for (j, (d, min)) in [(1., 16.), (1.35, 12.)].into_iter().enumerate() {
            let l = luma(rgb, dim, [p[0] - d * n[0], p[1] - d * n[1]])?;
            let r = luma(rgb, dim, [p[0] + d * n[0], p[1] + d * n[1]])?;
            if c - l.max(r) >= min {
                hit[j] += 1;
            }
        }
    }
    Some(hit)
}
pub(super) fn observe(
    rgb: &[u8],
    dim: [usize; 2],
    m: &[f64; 8],
    rect: [f64; 4],
    inferred: bool,
) -> Trace {
    let mut out = Trace {
        state: State::IndeterminateProjection,
        source_extent_px: None,
        row_interval_fraction: None,
        uv_interval: None,
        projected_probe_carrier_px: None,
        best_support_counts: None,
    };
    if inferred {
        out.state = State::InapplicableRepeat;
        return out;
    }
    let [w, h] = dim;
    let [u0, v0, u1, v1] = rect;
    if !(2..=1024).contains(&w)
        || !(2..=1024).contains(&h)
        || w.checked_mul(h).and_then(|v| v.checked_mul(3)) != Some(rgb.len())
        || !rect.iter().all(|v| (0.0..=1.0).contains(v))
        || u0 >= u1
        || v0 >= v1
    {
        return out;
    }
    let (u, v) = ((u0 + u1) * 0.5, (v0 + v1) * 0.5);
    let (Some(a), Some(b), Some(c), Some(d)) =
        (at(m, u0, v), at(m, u1, v), at(m, u, v0), at(m, u, v1))
    else {
        return out;
    };
    let extent = [distance(a, b), distance(c, d)];
    out.source_extent_px = Some(extent);
    if extent[0] < 8. || extent[1] < 8. {
        out.state = State::InsufficientSourcePixels;
        return out;
    }
    let t = |i: usize| 0.19 + 0.62 * i as f64 / (GRID - 1) as f64;
    let vs = |f: f64| v0 + (v1 - v0) * f;
    let mut first = None;
    let mut best: Option<(usize, [usize; 3])> = None;
    let mut last = None;
    let mut any = false;
    for i in 0..GRID {
        let Some(z) = scan(rgb, dim, m, rect, vs(t(i))) else {
            continue;
        };
        any = true;
        if z[0] * 100 < 62 * z[2] || z[1] * 100 < 62 * z[2] {
            continue;
        }
        if let Some(last) = last {
            if i != last + 1 {
                out.state = State::MultiplePeaks;
                return out;
            }
        }
        first.get_or_insert(i);
        last = Some(i);
        if best.is_none_or(|(_, b)| z[0].min(z[1]) * b[2] > b[0].min(b[1]) * z[2]) {
            best = Some((i, z));
        }
    }
    let (Some(first), Some(last), Some((center, hits))) = (first, last, best) else {
        if any {
            out.state = State::NoStableTrace;
        }
        return out;
    };
    let pad = 0.5 * 0.62 / (GRID - 1) as f64;
    let f = [(t(first) - pad).max(0.19), (t(last) + pad).min(0.81)];
    out.state = if first == 0 || last == GRID - 1 {
        State::SearchEdge
    } else {
        State::UnclassifiedHorizontalTrace
    };
    out.row_interval_fraction = Some(f);
    out.uv_interval = Some(f.map(vs));
    out.projected_probe_carrier_px =
        at(m, u0, vs(t(center)))
            .zip(at(m, u1, vs(t(center))))
            .map(|(a, b)| {
                let margin = 0.12_f64.max(2.0 / distance(a, b));
                let mix = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                [mix(margin), mix(1. - margin)]
            });
    out.best_support_counts = Some(hits);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn image(lines: &[usize], step: bool) -> Vec<u8> {
        let mut rgb = vec![50; 64 * 48 * 3];
        for y in 0..48 {
            if lines.contains(&y) || (step && y >= 24) {
                rgb[y * 64 * 3..(y + 1) * 64 * 3].fill(180);
            }
        }
        rgb
    }
    #[test]
    fn single_trace_multiple_peak_step_and_repeat_are_distinct() {
        let m = [63., 0., 0., 0., 47., 0., 0., 0.];
        let r = [0.1, 0.1, 0.9, 0.9];
        let dim = [64, 48];
        let t = observe(&image(&[24], false), dim, &m, r, false);
        assert_eq!(t.state, State::UnclassifiedHorizontalTrace);
        let uv = t.uv_interval.unwrap();
        assert!(uv[0] <= 24.5 / 47. && uv[1] >= 24. / 47.);
        assert_eq!(
            observe(&image(&[18, 30], false), dim, &m, r, false).state,
            State::MultiplePeaks
        );
        assert_eq!(
            observe(&image(&[], true), dim, &m, r, false).state,
            State::NoStableTrace
        );
        assert_eq!(
            observe(&image(&[5], false), dim, &m, r, false).state,
            State::NoStableTrace
        );
        assert_eq!(
            observe(&image(&[24], false), dim, &m, r, true).state,
            State::InapplicableRepeat
        );
        assert_eq!(
            observe(&image(&[24], false), dim, &m, [0.1, 0.1, 0.15, 0.2], false).state,
            State::InsufficientSourcePixels
        );
        assert_eq!(
            observe(&[1, 2], dim, &m, r, false).state,
            State::IndeterminateProjection
        );
    }
}

/// Independent straight edge support along an estimated image plane. Pixel
/// gradients at +/-1.5 original px, signed support ensures a random texture
/// is not counted as a coherent edge. The output is lexical image evidence,
/// not topology, depth, confirmed grids, or a part classification.
pub(super) fn plane_edges(rgb: &[u8], dim: [usize; 2], m: &[f64; 8]) -> serde_json::Value {
    use serde_json::json;
    let [w, h] = dim;
    if w < 2 || h < 2 || w.checked_mul(h).and_then(|n| n.checked_mul(3)) != Some(rgb.len()) {
        return json!({"state":"invalid_raster","axes":[]});
    }
    let mut axes = Vec::new();
    for axis in ["vertical", "horizontal"] {
        let vertical = axis == "vertical";
        let ends = |t: f64| {
            if vertical {
                at(m, t, 0.05).zip(at(m, t, 0.95))
            } else {
                at(m, 0.05, t).zip(at(m, 0.95, t))
            }
        };
        let Some((p, q)) = ends(0.5) else {
            axes.push(json!({"direction":axis,"state":"indeterminate_projection","candidates":[]}));
            continue;
        };
        let Some((lo, hi)) = (if vertical {
            at(m, 0., 0.5).zip(at(m, 1., 0.5))
        } else {
            at(m, 0.5, 0.).zip(at(m, 0.5, 1.))
        }) else {
            axes.push(json!({"direction":axis,"state":"indeterminate_projection","candidates":[]}));
            continue;
        };
        let n = (distance(p, q).floor() as usize).min(96);
        let steps = (distance(lo, hi).floor() as usize).min(1024);
        if n < 24 || steps < 20 {
            axes.push(
                json!({"direction":axis,"state":"insufficient_source_pixels","candidates":[]}),
            );
            continue;
        }
        let mut candidates = Vec::new();
        let mut active: Option<(usize, usize, usize, i32, [usize; 3])> = None;
        let t = |i: usize| i as f64 / steps as f64;
        let finish = |a: (usize, usize, usize, i32, [usize; 3])| {
            let (first, last, best, polarity, counts) = a;
            json!({"fraction_interval":[t(first),t(last)],"best_fraction":t(best),"signed_polarity":polarity,
                "support_positive_negative_total":counts,"probe_carrier_source_px":ends(t(best)).map(|(a,b)|[a,b])})
        };
        for i in 1..steps {
            let score = ends(t(i)).and_then(|(a, b)| {
                let len = distance(a, b);
                if len < 24. {
                    return None;
                }
                let normal = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
                let count = n.min(len.floor() as usize);
                if count < 24 {
                    return None;
                }
                let mut pos = 0;
                let mut neg = 0;
                for j in 0..count {
                    let s = j as f64 / (count - 1) as f64;
                    let p = [a[0] + s * (b[0] - a[0]), a[1] + s * (b[1] - a[1])];
                    let left = luma(rgb, dim, [p[0] - 1.5 * normal[0], p[1] - 1.5 * normal[1]])?;
                    let right = luma(rgb, dim, [p[0] + 1.5 * normal[0], p[1] + 1.5 * normal[1]])?;
                    if right - left >= 20. {
                        pos += 1;
                    } else if left - right >= 20. {
                        neg += 1;
                    }
                }
                let major = pos.max(neg);
                if major * 100 < 35 * count || major * 100 < 75 * (pos + neg) {
                    return None;
                }
                Some((if pos >= neg { 1 } else { -1 }, [pos, neg, count]))
            });
            if let Some((polarity, counts)) = score {
                if let Some((first, last, best, old, prior)) = active.take() {
                    if old == polarity && i == last + 1 {
                        let stronger = counts[0].max(counts[1]) * prior[2]
                            > prior[0].max(prior[1]) * counts[2];
                        active = Some((
                            first,
                            i,
                            if stronger { i } else { best },
                            old,
                            if stronger { counts } else { prior },
                        ));
                    } else {
                        candidates.push(finish((first, last, best, old, prior)));
                        active = Some((i, i, i, polarity, counts));
                    }
                } else {
                    active = Some((i, i, i, polarity, counts));
                }
            } else if let Some(a) = active.take() {
                candidates.push(finish(a));
            }
            if candidates.len() > 64 {
                break;
            }
        }
        if let Some(a) = active.take() {
            candidates.push(finish(a));
        }
        let state = if candidates.len() > 64 {
            candidates.clear();
            "too_many_candidates"
        } else {
            "pixel_gradient_support_only"
        };
        axes.push(
            json!({"direction":axis,"state":state,"candidates":candidates,"fraction_steps":steps}),
        );
    }
    json!({"schema":"tomoai.facade-plane-edge-evidence/1","axes":axes,"not_semantic_or_metric_grid":true,"can_generate_geometry":false})
}

#[cfg(test)]
mod plane_edge_tests {
    use super::*;
    #[test]
    fn signed_plane_edge_support_recovers_steps_not_flat_field() {
        let (w, h) = (128, 96);
        let m = [127., 0., 0., 0., 95., 0., 0., 0.];
        let mut rgb = vec![40u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let c = 40 + if x >= 64 { 70 } else { 0 } + if y >= 48 { 70 } else { 0 };
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(c);
            }
        }
        let r = plane_edges(&rgb, [w, h], &m);
        let axes = r["axes"].as_array().unwrap();
        for a in axes {
            let lines = a["candidates"].as_array().unwrap();
            assert_eq!(lines.len(), 1, "{a}");
            let p = lines[0]["best_fraction"].as_f64().unwrap();
            assert!((p - 0.5).abs() < 0.025);
        }
        let r = plane_edges(&vec![100; w * h * 3], [w, h], &m);
        assert!(r["axes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["candidates"].as_array().unwrap().is_empty()));
    }
}
