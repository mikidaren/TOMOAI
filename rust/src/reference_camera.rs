//! Projective display calibration against two locally estimated facade
//! charts and a declared rectangular world frame. Not a physical camera,
//! survey, source identity, silhouette classification or geometry authority.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ChartFit {
    pub world_to_pixel: [[f64; 4]; 3],
    pub rmse_px: f64,
    pub max_error_px: f64,
    pub normal_equation_pivot_ratio: f64,
    pub declared_frame_not_measured: bool,
}
impl ChartFit {
    pub fn project(&self, p: [f64; 3]) -> Result<[f64; 3]> {
        let q = self
            .world_to_pixel
            .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
        if q.iter().any(|v| !v.is_finite()) || q[2] <= 1e-6 {
            return Err(bad("projection crosses near plane"));
        }
        Ok([q[0] / q[2], q[1] / q[2], q[2]])
    }
}
fn solve(mut a: [[f64; 12]; 11]) -> Option<([f64; 11], f64)> {
    let norm = a
        .iter()
        .flat_map(|r| r[..11].iter().map(|v| v.abs()))
        .fold(0., f64::max);
    if !norm.is_finite() || norm <= 0. {
        return None;
    }
    let mut min = f64::INFINITY;
    let mut max: f64 = 0.;
    for k in 0..11 {
        let i = (k..11).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        a.swap(k, i);
        let pivot = a[k][k];
        let abs = pivot.abs();
        if !abs.is_finite() || abs < norm * 1e-10 {
            return None;
        }
        min = min.min(abs);
        max = max.max(abs);
        for j in k..12 {
            a[k][j] /= pivot;
        }
        for i in 0..11 {
            if i != k {
                let f = a[i][k];
                for j in k..12 {
                    a[i][j] -= f * a[k][j];
                }
            }
        }
    }
    let x = std::array::from_fn(|i| a[i][11]);
    if x.iter().any(|v| !v.is_finite()) {
        return None;
    }
    Some((x, min / max))
}
pub fn fit_two_planes(
    origin: [f64; 2],
    length: f64,
    depth: f64,
    bottom: f64,
    top: f64,
    left: [[f64; 2]; 4],
    right: [[f64; 2]; 4],
    min_z: f64,
    max_z: f64,
) -> Result<ChartFit> {
    if [
        length, depth, bottom, top, min_z, max_z, origin[0], origin[1],
    ]
    .iter()
    .any(|v| !v.is_finite())
        || length <= 0.
        || depth <= 0.
        || top <= bottom
        || max_z < top
        || min_z > bottom
        || depth.min(length) / depth.max(length) < 0.001
        || (top - bottom) / length.max(depth) < 0.001
        || left[1] != right[0]
        || left[2] != right[3]
    {
        return Err(bad("degenerate or inconsistent two-plane mapping"));
    }
    let [x, y] = origin;
    let world = [
        [x, y, top],
        [x + length, y, top],
        [x + length, y, bottom],
        [x, y, bottom],
        [x + length, y + depth, top],
        [x + length, y + depth, bottom],
    ];
    let pixel = [left[0], left[1], left[2], left[3], right[1], right[2]];
    if pixel.iter().flatten().any(|v| !v.is_finite()) {
        return Err(bad("nonfinite image corners"));
    }
    let c: [f64; 3] = std::array::from_fn(|i| world.iter().map(|v| v[i]).sum::<f64>() / 6.);
    let pc: [f64; 2] = std::array::from_fn(|i| pixel.iter().map(|v| v[i]).sum::<f64>() / 6.);
    let ws = (world
        .iter()
        .map(|v| (0..3).map(|i| (v[i] - c[i]).powi(2)).sum::<f64>())
        .sum::<f64>()
        / 6.)
        .sqrt();
    let ps = (pixel
        .iter()
        .map(|v| (0..2).map(|i| (v[i] - pc[i]).powi(2)).sum::<f64>())
        .sum::<f64>()
        / 6.)
        .sqrt();
    if ws <= 1e-6 || ps < 2. {
        return Err(bad("insufficient world/image span"));
    }
    let mut normal = [[0.; 12]; 11];
    for (w, p) in world.iter().zip(pixel) {
        let q = [
            (w[0] - c[0]) / ws,
            (w[1] - c[1]) / ws,
            (w[2] - c[2]) / ws,
            1.,
        ];
        let u = (p[0] - pc[0]) / ps;
        let v = (p[1] - pc[1]) / ps;
        let rows = [
            [
                q[0],
                q[1],
                q[2],
                1.,
                0.,
                0.,
                0.,
                0.,
                -u * q[0],
                -u * q[1],
                -u * q[2],
                u,
            ],
            [
                0.,
                0.,
                0.,
                0.,
                q[0],
                q[1],
                q[2],
                1.,
                -v * q[0],
                -v * q[1],
                -v * q[2],
                v,
            ],
        ];
        for row in rows {
            for i in 0..11 {
                for j in 0..12 {
                    normal[i][j] += row[i] * row[j];
                }
            }
        }
    }
    let (a, piv) = solve(normal).ok_or_else(|| bad("projective fit rank insufficient"))?;
    if piv < 1e-8 {
        return Err(bad("near-degenerate normalized projective fit"));
    }
    let pn = [
        [a[0], a[1], a[2], a[3]],
        [a[4], a[5], a[6], a[7]],
        [a[8], a[9], a[10], 1.],
    ];
    let mut p = [[0.; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            p[i][j] = pn[i][j] / ws;
        }
        p[i][3] = pn[i][3] - (0..3).map(|j| p[i][j] * c[j]).sum::<f64>();
    }
    for j in 0..4 {
        p[0][j] = ps * p[0][j] + pc[0] * p[2][j];
        p[1][j] = ps * p[1][j] + pc[1] * p[2][j];
    }
    let mut fit = ChartFit {
        world_to_pixel: p,
        rmse_px: 0.,
        max_error_px: 0.,
        normal_equation_pivot_ratio: piv,
        declared_frame_not_measured: true,
    };
    let mut sum = 0.;
    for (w, target) in world.iter().zip(pixel) {
        let q = fit.project(*w)?;
        let err = ((q[0] - target[0]).powi(2) + (q[1] - target[1]).powi(2)).sqrt();
        sum += err * err;
        fit.max_error_px = fit.max_error_px.max(err);
    }
    fit.rmse_px = (sum / 6.).sqrt();
    if fit.max_error_px > 3. || fit.rmse_px > 2. {
        return Err(bad("corner reprojection fit insufficient"));
    }
    // Sign and near margin across whole declared volume, not just fitted points.
    for xx in [x, x + length] {
        for yy in [y, y + depth] {
            for zz in [min_z, max_z] {
                if fit.project([xx, yy, zz])?[2] < 0.05 {
                    return Err(bad("reference volume crosses near-depth margin"));
                }
            }
        }
    }
    Ok(fit)
}
fn plane_corners(v: &Value) -> Result<[[f64; 2]; 4]> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| bad("four plane corners"))?;
    let mut q = [[0.; 2]; 4];
    for i in 0..4 {
        for j in 0..2 {
            q[i][j] = a[i][j]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| bad("plane corner"))?;
        }
    }
    Ok(q)
}
pub fn fit_from_reference_frame(frame: &Value, faces: &[Value]) -> Result<ChartFit> {
    let f = |k: &str| {
        frame[k]
            .as_i64()
            .map(|n| n as f64 / 1000.)
            .ok_or_else(|| bad("frame numeric evidence"))
    };
    let left = faces
        .iter()
        .find(|v| v["facade"]["orientation"] == "negative_y")
        .ok_or_else(|| bad("front facade required"))?;
    let right = faces
        .iter()
        .find(|v| v["facade"]["orientation"] == "positive_x")
        .ok_or_else(|| bad("right facade required"))?;
    if left["rgb_sha256"] != right["rgb_sha256"]
        || left["calibration"]["basis"] != "local_image_plane_estimate"
        || right["calibration"]["basis"] != "local_image_plane_estimate"
        || left["facade"]["origin_mm"][2] != right["facade"]["origin_mm"][2]
        || left["facade"]["height_mm"] != right["facade"]["height_mm"]
    {
        return Err(bad(
            "same-image shared physical outer envelope level required",
        ));
    }
    let num = |v: &Value| {
        v.as_i64()
            .map(|n| n as f64 / 1000.)
            .ok_or_else(|| bad("coordinate evidence"))
    };
    let bottom = num(&left["facade"]["origin_mm"][2])?;
    let top = bottom + num(&left["facade"]["height_mm"])?;
    fit_two_planes(
        [num(&frame["origin_mm"][0])?, num(&frame["origin_mm"][1])?],
        f("length_mm")?,
        f("depth_mm")?,
        bottom,
        top,
        plane_corners(&left["calibration"]["corners_px"])?,
        plane_corners(&right["calibration"]["corners_px"])?,
        num(&frame["origin_mm"][2])?,
        f("roof_z_mm")? + f("roof_thickness_mm")? + f("parapet_height_mm")? + 25.,
    )
}
pub fn review_reference_camera(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, crate::reference_session::MAX_REFERENCE_SESSION_BYTES)
        .map_err(|_| bad("reference input"))?;
    let plan = crate::reference_session::plan_reference_session(bytes)?;
    if plan["state"] != "partial_isolated_plan" {
        return Err(bad("valid declared reference plan required"));
    }
    let e = &v["evidence"];
    let fit = fit_from_reference_frame(
        &e["frame"],
        e["facades"]
            .as_array()
            .ok_or_else(|| bad("facade evidence missing"))?,
    )?;
    Ok(
        json!({"schema":"tomoai.reference-camera-review/1","fit":fit,"world_mapping":"common outer envelope corner, not recessed end facade return","image_calibration_only":true,"physical_camera_verified":false,"survey_dimensions_verified":false,"execution_authorized":false}),
    )
}
