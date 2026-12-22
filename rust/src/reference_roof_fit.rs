//! Local constrained photo-appearance optimization. The declared depth and
//! setback are frozen; only along-wall position, width and height of a
//! conceptual box vary. Pixel bbox objective is not a survey or held-out
//! geometry accuracy certificate.
use crate::{
    reference_camera::ChartFit,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Serialize)]
pub struct RoofBoxFit {
    pub origin_mm: [i64; 3],
    pub size_mm: [i64; 3],
    pub target_bbox_px: [f64; 4],
    pub projection_ridge_px: [[f64; 2]; 2],
    pub clip_pad_px: f64,
    pub initial_projected_bbox_px: [f64; 4],
    pub fitted_projected_bbox_px: [f64; 4],
    pub initial_max_edge_error_px: f64,
    pub fitted_max_edge_error_px: f64,
    pub initial_squared_error_px: f64,
    pub fitted_squared_error_px: f64,
    pub actual_physical_depth_verified: bool,
}
fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn hull(mut p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return vec![];
    }
    let mut lo = Vec::new();
    let mut hi = Vec::new();
    for &q in &p {
        while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], q) <= 0. {
            lo.pop();
        }
        lo.push(q);
    }
    for &q in p.iter().rev() {
        while hi.len() >= 2 && cross(hi[hi.len() - 2], hi[hi.len() - 1], q) <= 0. {
            hi.pop();
        }
        hi.push(q);
    }
    lo.pop();
    hi.pop();
    lo.extend(hi);
    lo
}
fn clip(p: Vec<[f64; 2]>, f: impl Fn([f64; 2]) -> f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    if p.is_empty() {
        return out;
    }
    let mut a = *p.last().unwrap();
    let mut fa = f(a);
    for b in p {
        let fb = f(b);
        if (fa >= 0.) != (fb >= 0.) {
            let t = fa / (fa - fb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
        if fb >= 0. {
            out.push(b);
        }
        a = b;
        fa = fb;
    }
    out
}
pub fn visible_box_bbox(
    camera: &ChartFit,
    origin: [i64; 3],
    size: [i64; 3],
    ridge: [[f64; 2]; 2],
    pad: f64,
) -> Result<[f64; 4]> {
    if size.iter().any(|v| *v <= 0) {
        return Err(bad("invalid roof box size"));
    }
    let lo = origin.map(|n| n as f64 / 1000.);
    let hi = std::array::from_fn(|i| (origin[i] + size[i]) as f64 / 1000.);
    visible_box_bbox_world(camera, lo, hi, ridge, pad)
}
pub fn visible_box_bbox_world(
    camera: &ChartFit,
    lo: [f64; 3],
    hi: [f64; 3],
    ridge: [[f64; 2]; 2],
    pad: f64,
) -> Result<[f64; 4]> {
    if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] >= hi[i])
        || ridge[1][0] - ridge[0][0] <= 3.
        || !pad.is_finite()
    {
        return Err(bad("invalid roof projection envelope"));
    }
    let mut pixels = Vec::new();
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                let q = camera.project([x, y, z])?;
                pixels.push([q[0], q[1]]);
            }
        }
    }
    let mut poly = hull(pixels);
    poly = clip(poly, |p| p[0] - ridge[0][0]);
    poly = clip(poly, |p| ridge[1][0] - p[0]);
    let m = (ridge[1][1] - ridge[0][1]) / (ridge[1][0] - ridge[0][0]);
    poly = clip(poly, |p| {
        ridge[0][1] + m * (p[0] - ridge[0][0]) - pad - p[1]
    });
    if poly.len() < 3 {
        return Err(bad("projected rooftop not visible above ridge"));
    }
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in poly {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].min(p[1]);
        b[2] = b[2].max(p[0]);
        b[3] = b[3].max(p[1]);
    }
    if b.iter().any(|v| !v.is_finite()) || b[2] <= b[0] || b[3] <= b[1] {
        return Err(bad("invalid visible roof bbox"));
    }
    Ok(b)
}
fn errors(a: [f64; 4], b: [f64; 4]) -> (f64, f64) {
    let e = std::array::from_fn::<f64, 4, _>(|i| (a[i] - b[i]).abs());
    (
        e.iter().map(|x| x * x).sum(),
        e.into_iter().fold(0., f64::max),
    )
}
pub fn fit_visual_box(
    camera: &ChartFit,
    initial_origin: [i64; 3],
    initial_size: [i64; 3],
    axis: usize,
    interior_lo: i64,
    interior_hi: i64,
    ridge: [[f64; 2]; 2],
    pad: f64,
    target: [f64; 4],
) -> Result<RoofBoxFit> {
    if axis > 1
        || interior_hi <= interior_lo
        || target.iter().any(|x| !x.is_finite())
        || target[2] <= target[0]
        || target[3] <= target[1]
    {
        return Err(bad("invalid roof silhouette objective"));
    }
    let initial = visible_box_bbox(camera, initial_origin, initial_size, ridge, pad)?;
    let (initial_sq, initial_max) = errors(initial, target);
    let mut p = [initial_origin[axis], initial_size[axis], initial_size[2]];
    let mut best = (initial_sq, initial_max, initial);
    let max_height = initial_size[2]
        .checked_mul(2)
        .ok_or_else(|| bad("roof height cap"))?
        .min(30000);
    let eval = |q: [i64; 3]| -> Option<(f64, f64, [f64; 4])> {
        if q[0] < interior_lo
            || q[1] < 100
            || q[0] + q[1] > interior_hi
            || !(100..=max_height).contains(&q[2])
        {
            return None;
        }
        let mut o = initial_origin;
        let mut s = initial_size;
        o[axis] = q[0];
        s[axis] = q[1];
        s[2] = q[2];
        let b = visible_box_bbox(camera, o, s, ridge, pad).ok()?;
        let (e, m) = errors(b, target);
        Some((e, m, b))
    };
    for step in [2000, 1000, 500, 250, 100, 25, 5, 1] {
        for _ in 0..12 {
            let mut improved = false;
            for j in 0..3 {
                for sign in [-1, 1] {
                    let mut q = p;
                    q[j] += sign * step;
                    if let Some(v) = eval(q) {
                        if v.0 + 1e-9 < best.0 {
                            p = q;
                            best = v;
                            improved = true
                        }
                    }
                }
            }
            if !improved {
                break;
            }
        }
    }
    if best.1 > 6. || best.0 > initial_sq + 1e-9 {
        return Err(bad(
            "visual rooftop cannot fit the reference bbox under declared depth/setback",
        ));
    }
    let mut o = initial_origin;
    let mut s = initial_size;
    o[axis] = p[0];
    s[axis] = p[1];
    s[2] = p[2];
    Ok(RoofBoxFit {
        origin_mm: o,
        size_mm: s,
        target_bbox_px: target,
        projection_ridge_px: ridge,
        clip_pad_px: pad,
        initial_projected_bbox_px: initial,
        fitted_projected_bbox_px: best.2,
        initial_max_edge_error_px: initial_max,
        fitted_max_edge_error_px: best.1,
        initial_squared_error_px: initial_sq,
        fitted_squared_error_px: best.0,
        actual_physical_depth_verified: false,
    })
}
