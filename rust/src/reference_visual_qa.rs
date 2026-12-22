//! Same-frame original-pixel diagnostic, not a metric survey or semantic
//! correspondence test. Local masks and actual render/camera identities are
//! declared by the trusted host; byte digests are verified, native render
//! linkage is not authenticated by these pixel metrics.
use crate::{
    public_source_acquisition::bounded_file,
    reference_input::decode,
    request::strict_json_bounded,
    source_receipt::{
        parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, SourceLocation,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, io::Cursor, path::Path};
pub const MAX_INPUT: usize = 256 * 1024;
const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_PIXELS: usize = 300_000;
const INF: i64 = 1_000_000_000;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn h(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn token(s: &str) -> bool {
    s.strip_suffix(".png").is_some_and(|p| {
        !p.is_empty()
            && p.len() <= 64
            && p.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalImage {
    filename: String,
    receipt_json: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Render {
    image: LocalImage,
    native_archive_sha256: String,
    camera_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    target: LocalImage,
    comparison_mask: LocalImage,
    baseline: Render,
    candidate: Render,
    policy: String,
}
fn read(
    root: &Path,
    img: &LocalImage,
    ids: &mut BTreeSet<String>,
    files: &mut BTreeSet<String>,
) -> Result<(Vec<u8>, String)> {
    if !token(&img.filename) || !files.insert(img.filename.clone()) {
        return Err(bad("distinct simple local PNG tokens required"));
    }
    let p = parse_source_receipt(&img.receipt_json)?;
    if !matches!(&p.source, SourceLocation::HostLocalRef { .. })
        || !matches!(&p.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="image/png")
        || !ids.insert(p.source_id.clone())
    {
        return Err(bad("distinct host local PNG receipts required"));
    }
    let b = bounded_file(&root.join(&img.filename), MAX_IMAGE)?;
    verify_supplied_bytes(&p, Some(&b))?;
    Ok((b, p.source_id))
}
fn grayscale_mask(raw: &[u8]) -> Result<(usize, usize, Vec<bool>)> {
    let d = png::Decoder::new_with_limits(
        Cursor::new(raw),
        png::Limits {
            bytes: 4 * 1024 * 1024,
        },
    );
    let mut r = d
        .read_info()
        .map_err(|_| bad("comparison mask PNG header"))?;
    let i = r.info();
    let (w, h) = (i.width as usize, i.height as usize);
    if w < 3
        || h < 3
        || w > 1024
        || h > 1024
        || w * h > MAX_PIXELS
        || i.color_type != png::ColorType::Grayscale
        || i.bit_depth != png::BitDepth::Eight
        || i.animation_control.is_some()
        || i.trns.is_some()
    {
        return Err(bad("bounded static binary grayscale8 mask required"));
    }
    let n = r.output_buffer_size().ok_or_else(|| bad("mask size"))?;
    if n != w * h {
        return Err(bad("mask shape"));
    }
    let mut p = vec![0; n];
    let o = r.next_frame(&mut p).map_err(|_| bad("mask decode"))?;
    r.finish().map_err(|_| bad("mask incomplete"))?;
    if o.buffer_size() != n || p.iter().any(|x| !matches!(x, 0 | 255)) {
        return Err(bad("mask must be binary 0/255"));
    }
    Ok((w, h, p.into_iter().map(|v| v == 255).collect()))
}
fn edges(rgb: &[u8], w: usize, h: usize, mask: &[bool]) -> Vec<bool> {
    // Exact integer Rec.709 weights scaled by 10,000 make threshold
    // membership independent of floating point rounding / FMA.
    let l = rgb
        .chunks_exact(3)
        .map(|p| 2126 * i64::from(p[0]) + 7152 * i64::from(p[1]) + 722 * i64::from(p[2]))
        .collect::<Vec<_>>();
    let mut out = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !mask[i] {
                continue;
            }
            let gx = if x > 0 && x + 1 < w {
                l[i + 1] - l[i - 1]
            } else {
                0
            };
            let gy = if y > 0 && y + 1 < h {
                l[i + w] - l[i - w]
            } else {
                0
            };
            out[i] = gx * gx + gy * gy >= 300_000_i64.pow(2);
        }
    }
    out
}
// Exact squared Euclidean distance transform on an integer raster (lower
// envelope of one-dimensional parabolas, separable across x and y).
fn edt1(f: &[i64]) -> Vec<i64> {
    let mut v = Vec::<usize>::new();
    let mut z = Vec::<f64>::new();
    for (q, &value) in f.iter().enumerate() {
        if value == INF {
            continue;
        }
        while let Some(&p) = v.last() {
            let q2 = (q * q) as i64;
            let p2 = (p * p) as i64;
            let s = (value + q2 - f[p] - p2) as f64 / (2. * (q - p) as f64);
            if s <= *z.last().unwrap() {
                v.pop();
                z.pop();
            } else {
                v.push(q);
                z.push(s);
                break;
            }
        }
        if v.is_empty() {
            v.push(q);
            z.push(f64::NEG_INFINITY);
        }
    }
    if v.is_empty() {
        return vec![INF; f.len()];
    }
    let mut k = 0;
    (0..f.len())
        .map(|q| {
            while k + 1 < v.len() && z[k + 1] < (q as f64) {
                k += 1;
            }
            let d = q.abs_diff(v[k]) as i64;
            d * d + f[v[k]]
        })
        .collect()
}
fn edt(e: &[bool], w: usize, h: usize) -> Vec<i64> {
    let mut temp = vec![INF; w * h];
    let mut out = vec![INF; w * h];
    for y in 0..h {
        let a = e[y * w..(y + 1) * w]
            .iter()
            .map(|x| if *x { 0 } else { INF })
            .collect::<Vec<_>>();
        temp[y * w..(y + 1) * w].copy_from_slice(&edt1(&a));
    }
    for x in 0..w {
        let a = (0..h).map(|y| temp[y * w + x]).collect::<Vec<_>>();
        for (y, v) in edt1(&a).into_iter().enumerate() {
            out[y * w + x] = v;
        }
    }
    out
}
fn distances(e: &[bool], to: &[i64]) -> Result<(usize, f64, f64)> {
    let mut a = e
        .iter()
        .zip(to)
        .filter_map(|(e, d)| e.then_some(*d))
        .collect::<Vec<_>>();
    if a.is_empty() || a.iter().any(|x| *x == INF) {
        return Err(bad("no comparable edge evidence"));
    }
    a.sort_unstable();
    let within = a.iter().filter(|d| **d <= 4).count();
    // Higher quantile uses ceil(0.9*(n-1)), deterministic integer index.
    let at = (9 * (a.len() - 1) + 9) / 10;
    Ok((
        a.len(),
        (a[at] as f64).sqrt(),
        within as f64 / a.len() as f64,
    ))
}
fn metric(a: &[bool], b: &[bool], w: usize, h: usize) -> Result<Value> {
    let (na, ab, recall) = distances(a, &edt(b, w, h))?;
    let (nb, ba, precision) = distances(b, &edt(a, w, h))?;
    Ok(
        json!({"target_edge_pixels":na,"candidate_edge_pixels":nb,"target_to_candidate_p90_px":ab,"candidate_to_target_p90_px":ba,
        "symmetric_p90_px":ab.max(ba),"recall_within_2_original_px":recall,"precision_within_2_original_px":precision}),
    )
}
// Local, illumination-relative darkness is an appearance proxy, not
// semantic glass/niche detection. Fixed 9x9 original-pixel neighbourhood;
// integer luminance difference from local mean >=20 gray levels.
fn contrast_mask(rgb: &[u8], w: usize, h: usize, mask: &[bool]) -> Vec<bool> {
    let lum = rgb
        .chunks_exact(3)
        .map(|p| 2126 * i64::from(p[0]) + 7152 * i64::from(p[1]) + 722 * i64::from(p[2]))
        .collect::<Vec<_>>();
    let stride = w + 1;
    let mut prefix = vec![0i64; stride * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            prefix[(y + 1) * stride + x + 1] =
                lum[y * w + x] + prefix[y * stride + x + 1] + prefix[(y + 1) * stride + x]
                    - prefix[y * stride + x];
        }
    }
    let mut out = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !mask[i] {
                continue;
            }
            let (x0, x1, y0, y1) = (
                x.saturating_sub(4),
                (x + 5).min(w),
                y.saturating_sub(4),
                (y + 5).min(h),
            );
            let sum =
                prefix[y1 * stride + x1] - prefix[y1 * stride + x0] - prefix[y0 * stride + x1]
                    + prefix[y0 * stride + x0];
            let n = ((x1 - x0) * (y1 - y0)) as i64;
            out[i] = sum - n * lum[i] >= n * 200_000;
        }
    }
    out
}
fn local_contrast_metric(a: &[bool], b: &[bool], eligible: usize) -> Value {
    let mut ta = 0;
    let mut ca = 0;
    let mut hit = 0;
    for (&x, &y) in a.iter().zip(b) {
        ta += usize::from(x);
        ca += usize::from(y);
        hit += usize::from(x && y);
    }
    let union = ta + ca - hit;
    json!({"target_pixels":ta,"candidate_pixels":ca,"target_coverage":ta as f64/eligible as f64,
        "candidate_coverage":ca as f64/eligible as f64,
        "iou":if union>0{Some(hit as f64/union as f64)}else{None},"recall":if ta>0{Some(hit as f64/ta as f64)}else{None},
        "appearance_proxy_not_semantic_window_or_depth":true})
}
fn evaluate(base: &Value, cand: &Value) -> Value {
    let v = |o: &Value, k: &str| o[k].as_f64().unwrap_or(f64::NAN);
    let (a, b) = (v(base, "symmetric_p90_px"), v(cand, "symmetric_p90_px"));
    let relative = if a > 0. { Some((a - b) / a) } else { None };
    let regression = ["target_to_candidate_p90_px", "candidate_to_target_p90_px"]
        .iter()
        .any(|k| v(cand, k) > v(base, k) + 1e-12)
        || [
            "recall_within_2_original_px",
            "precision_within_2_original_px",
        ]
        .iter()
        .any(|k| v(cand, k) + 1e-12 < v(base, k));
    let contrast_regression = base["local_dark_contrast"]["iou"]
        .as_f64()
        .zip(cand["local_dark_contrast"]["iou"].as_f64())
        .is_some_and(|(a, b)| b + 1e-12 < a);
    let regression = regression || contrast_regression;
    let enough = relative.is_some_and(|r| r >= 0.10);
    json!({"state":if enough&&!regression{"candidate_meets_local_pixel_improvement_gate"}else{"retain_baseline_no_verified_visual_improvement"},
        "relative_symmetric_p90_improvement":relative,"required_relative_improvement":0.10,"local_metric_regression":regression,"local_dark_contrast_regression":contrast_regression,
        "holdout_view":"not_run","semantic_visual_equivalence_verified":false,"architecture_visual_match_verified":false,
        "native_execution_authorized":false})
}
pub fn compare_reference_views(bytes: &[u8], root: &Path) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict local comparison request"))?;
    if !v.is_object() {
        return Err(bad("named comparison request required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("comparison request fields"))?;
    if r.schema != "tomoai.reference-visual-qa/1"
        || r.policy != "approximate_same_reference_view_local_diagnostic"
        || !root.is_absolute()
        || !h(&r.baseline.camera_sha256)
        || r.baseline.camera_sha256 != r.candidate.camera_sha256
        || !h(&r.baseline.native_archive_sha256)
        || !h(&r.candidate.native_archive_sha256)
        || r.baseline.native_archive_sha256 == r.candidate.native_archive_sha256
    {
        return Err(bad(
            "distinct native archive declarations and same declared view required",
        ));
    }
    let root = fs::canonicalize(root).map_err(|_| bad("comparison root"))?;
    let mut ids = BTreeSet::new();
    let mut files = BTreeSet::new();
    let (t, ti) = read(&root, &r.target, &mut ids, &mut files)?;
    let (mask, mi) = read(&root, &r.comparison_mask, &mut ids, &mut files)?;
    let (a, ai) = read(&root, &r.baseline.image, &mut ids, &mut files)?;
    let (b, bi) = read(&root, &r.candidate.image, &mut ids, &mut files)?;
    let source_png_sha = hash(&t);
    let baseline_png_sha = hash(&a);
    let candidate_png_sha = hash(&b);
    let mask_png_sha = hash(&mask);
    let (w, h, t) = decode(&t)?;
    let (aw, ah, a) = decode(&a)?;
    let (bw, bh, b) = decode(&b)?;
    let (mw, mh, mask) = grayscale_mask(&mask)?;
    if (w, h) != (aw, ah)
        || (w, h) != (bw, bh)
        || (w, h) != (mw, mh)
        || w * h > MAX_PIXELS
        || mask.iter().filter(|x| **x).count() < 100
        || t == a
        || t == b
    {
        return Err(bad(
            "same original pixel shape, meaningful mask and no copied target rendering required",
        ));
    }
    let coverage = mask.iter().filter(|x| **x).count();
    let te = edges(&t, w, h, &mask);
    let ae = edges(&a, w, h, &mask);
    let be = edges(&b, w, h, &mask);
    let mut base = metric(&te, &ae, w, h)?;
    let mut cand = metric(&te, &be, w, h)?;
    let tc = contrast_mask(&t, w, h, &mask);
    base["local_dark_contrast"] =
        local_contrast_metric(&tc, &contrast_mask(&a, w, h, &mask), coverage);
    cand["local_dark_contrast"] =
        local_contrast_metric(&tc, &contrast_mask(&b, w, h, &mask), coverage);
    let gate = evaluate(&base, &cand);
    Ok(
        json!({"schema":"tomoai.reference-visual-qa-report/1","policy":r.policy,"dimensions_px":[w,h],
        "eligible_pixels":coverage,"eligible_fraction":coverage as f64/(w*h)as f64,"target_source_id":ti,"mask_source_id":mi,
        "baseline":{"source_id":ai,"image_rgb_sha256":hash(&a),"native_archive_sha256_declared":r.baseline.native_archive_sha256,"metrics":base},
        "candidate":{"source_id":bi,"image_rgb_sha256":hash(&b),"native_archive_sha256_declared":r.candidate.native_archive_sha256,"metrics":cand},
        "target_rgb_sha256":hash(&t),"target_png_sha256":source_png_sha,"baseline_png_sha256":baseline_png_sha,"candidate_png_sha256":candidate_png_sha,"mask_png_sha256":mask_png_sha,"camera_sha256_declared":r.baseline.camera_sha256,"mask_scope_declared_not_verified":true,
        "intensity_gradient_threshold":30,"integer_luma_weights_scale_10000":[2126,7152,722],"pixel_metric_not_topology_or_survey":true,"render_to_native_link_declared_not_authenticated":true,
        "silhouette_iou":null,"gate":gate,"actual_model_calls":0,"actual_network_calls":0,"execution_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_euclidean_distance_matches_brute_force() {
        let (w, h) = (11, 8);
        let sites = [(1, 2), (7, 0), (9, 6)];
        let mut e = vec![false; w * h];
        for (x, y) in sites {
            e[y * w + x] = true;
        }
        let d = edt(&e, w, h);
        for y in 0..h {
            for x in 0..w {
                let v = sites
                    .iter()
                    .map(|(a, b)| (x.abs_diff(*a).pow(2) + y.abs_diff(*b).pow(2)) as i64)
                    .min()
                    .unwrap();
                assert_eq!(d[y * w + x], v);
            }
        }
    }
    #[test]
    fn meaningful_local_improvement_and_regression_are_distinct() {
        let (w, h) = (32, 20);
        let edge = |x| {
            let mut a = vec![false; w * h];
            for y in 2..18 {
                a[y * w + x] = true;
            }
            a
        };
        let t = edge(10);
        let base = metric(&t, &edge(14), w, h).unwrap();
        let close = metric(&t, &edge(11), w, h).unwrap();
        let far = metric(&t, &edge(16), w, h).unwrap();
        assert_eq!(base["symmetric_p90_px"], 4.0);
        assert_eq!(
            evaluate(&base, &close)["state"],
            "candidate_meets_local_pixel_improvement_gate"
        );
        assert_eq!(
            evaluate(&base, &far)["state"],
            "retain_baseline_no_verified_visual_improvement"
        );
        assert!(metric(&t, &vec![false; w * h], w, h).is_err());
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    fn image(x: usize, mask: bool) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 80, 80);
            enc.set_color(if mask {
                png::ColorType::Grayscale
            } else {
                png::ColorType::Rgb
            });
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let data = if mask {
                vec![255; 80 * 80]
            } else {
                let mut p = vec![0; 80 * 80 * 3];
                for y in 0..80 {
                    for i in 0..80 {
                        p[(y * 80 + i) * 3..(y * 80 + i) * 3 + 3].fill(if i < x {
                            30
                        } else {
                            220
                        });
                    }
                }
                p
            };
            w.write_image_data(&data).unwrap();
        }
        out
    }
    fn put(root: &Path, name: &str, bytes: &[u8]) -> Value {
        fs::write(root.join(format!("{name}.png")), bytes).unwrap();
        let receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":name,"publisher":"Fixture","title":"Fixture local image","source":{"kind":"host_local_ref","reference":name},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"image/png","bytes":bytes.len(),"sha256":hash(bytes),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
        json!({"filename":format!("{name}.png"),"receipt_json":receipt.to_string()})
    }
    #[test]
    fn actual_local_png_metric_and_tamper_camera_or_copy_refusal() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-visual-qa-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let target = image(20, false);
        let r = json!({"schema":"tomoai.reference-visual-qa/1","target":put(&root,"target",&target),
            "comparison_mask":put(&root,"mask",&image(0,true)),
            "baseline":{"image":put(&root,"baseline",&image(24,false)),"native_archive_sha256":"1".repeat(64),"camera_sha256":"a".repeat(64)},
            "candidate":{"image":put(&root,"candidate",&image(21,false)),"native_archive_sha256":"2".repeat(64),"camera_sha256":"a".repeat(64)},
            "policy":"approximate_same_reference_view_local_diagnostic"});
        let o = compare_reference_views(r.to_string().as_bytes(), &root).unwrap();
        assert_eq!(o["eligible_pixels"], 6400);
        assert_eq!(
            o["gate"]["state"],
            "candidate_meets_local_pixel_improvement_gate"
        );
        assert_eq!(o["gate"]["architecture_visual_match_verified"], false);
        let mut r = r;
        r["candidate"]["camera_sha256"] = json!("b".repeat(64));
        assert!(compare_reference_views(r.to_string().as_bytes(), &root).is_err());
        r["candidate"]["camera_sha256"] = r["baseline"]["camera_sha256"].clone();
        r["candidate"]["image"] = put(&root, "candidate", &target);
        assert!(compare_reference_views(r.to_string().as_bytes(), &root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
