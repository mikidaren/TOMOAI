//! Advisory query windows when a native source raster cannot be cleanly partitioned.
//! The original parent is always retained; no claim of separated sheets or cut safety.
use crate::types::{ErrorCode, Fault, Result};
use serde_json::{json, Value};
use std::path::Path;
type Rect = [usize; 4];
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn ink(rgb: &[u8], w: usize, x: usize, y: usize) -> bool {
    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3]
        .iter()
        .any(|v| *v != 255)
}
fn suggest(rgb: &[u8], w: usize, h: usize) -> Vec<(Rect, Value)> {
    let mut b = [w, h, 0, 0];
    let mut total = 0usize;
    for y in 0..h {
        for x in 0..w {
            if ink(rgb, w, x, y) {
                total += 1;
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x + 1);
                b[3] = b[3].max(y + 1);
            }
        }
    }
    if total == 0 {
        return vec![];
    }
    let bw = b[2] - b[0];
    let bh = b[3] - b[1];
    if bw < 32 || bh < 32 {
        return vec![];
    }
    let mut proposals = Vec::new();
    for axis in 0..2 {
        let n = if axis == 0 { bw } else { bh };
        let cross = if axis == 0 { bh } else { bw };
        let mut counts = vec![0usize; n];
        for y in b[1]..b[3] {
            for x in b[0]..b[2] {
                if ink(rgb, w, x, y) {
                    counts[if axis == 0 { x - b[0] } else { y - b[1] }] += 1;
                }
            }
        }
        let min_side = (n / 5).max(12);
        let span = (n / 25).max(8);
        // Candidate valleys need substantial ink on each side. Thin crossing
        // strokes stay in both overlapping windows, not erased or classified.
        let mut prefix = vec![0; n + 1];
        for i in 0..n {
            prefix[i + 1] = prefix[i] + counts[i];
        }
        if n <= 2 * min_side + span {
            continue;
        }
        let mut best: Option<(usize, usize, usize)> = None;
        for a in min_side..=n - min_side - span {
            let z = a + span;
            let inside = prefix[z] - prefix[a];
            let l = prefix[a];
            let r = prefix[n] - prefix[z];
            if inside == 0 || l * 6 < total || r * 6 < total {
                continue;
            }
            // Compare density against each side, with a separate measured absolute
            // bound for thin crossing display strokes. This is a hint, not a rejection.
            if inside * 100 > span * cross * 3
                || inside * a * 4 > l * span
                || inside * (n - z) * 4 > r * span
            {
                continue;
            }
            if best.is_none_or(|(old, _, _)| inside < old) {
                best = Some((inside, a, z))
            }
        }
        if let Some((inside, a, z)) = best {
            let (left, right) = if axis == 0 {
                ([0, 0, b[0] + z, h], [b[0] + a, 0, w, h])
            } else {
                ([0, 0, w, b[1] + z], [0, b[1] + a, w, h])
            };
            let ev = json!({"kind":"low_ink_density_overlap","axis":axis,"valley_pixel_bounds":if axis==0{[b[0]+a,b[1],b[0]+z,b[3]]}else{[b[0],b[1]+a,b[2],b[1]+z]},"nonwhite_pixels_in_valley":inside,"valley_area_px":span*cross,"overlap_preserved":true,"parent_ink_pixels":total,"left_ink_pixels":prefix[a],"right_ink_pixels":total-prefix[z]});
            proposals.push((left, ev.clone()));
            proposals.push((right, ev));
        }
    }
    if !proposals.is_empty() {
        return proposals;
    }
    // No reliable density valley: offer two overlapping source views along the
    // longest occupied dimension if both sides contain real observation pixels.
    // These are ordinary navigation crops, deliberately not declared building
    // components. The model can decline them, choose source titles/layers/blocks,
    // or ask another targeted region on the retained parent.
    let axis = usize::from(bh > bw);
    let n = if axis == 0 { bw } else { bh };
    let a = n / 3;
    let z = n - a;
    let (left, right) = if axis == 0 {
        ([0, 0, b[0] + z, h], [b[0] + a, 0, w, h])
    } else {
        ([0, 0, w, b[1] + z], [0, b[1] + a, w, h])
    };
    let count = |r: Rect| {
        let mut v = 0;
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                v += usize::from(ink(rgb, w, x, y));
            }
        }
        v
    };
    let (l, r) = (count(left), count(right));
    if l * 4 >= total && r * 4 >= total {
        let ev = json!({"kind":"overlapping_navigation_only","axis":axis,"parent_ink_pixels":total,"left_ink_pixels":l,"right_ink_pixels":r,"shared_ink_pixels":l+r-total,"overlap_preserved":true,"density_separator_found":false});
        vec![(left, ev.clone()), (right, ev)]
    } else {
        vec![]
    }
}
/// Caller supplies actual native PNG and matching projection mapping. Return
/// optional query suggestions, *never* an automatically partitioned sheet list.
pub(crate) fn suggest_ambiguous_ink_rois(
    png_path: &Path,
    mapping: &Value,
    region: [f64; 4],
) -> Result<Vec<Value>> {
    let raw = crate::public_source_acquisition::bounded_file(png_path, 4 * 1024 * 1024)?;
    let (w, h, rgb) = crate::reference_input::decode(&raw)?;
    let origin: [f64; 2] = serde_json::from_value(mapping["source_origin_xy"].clone())
        .map_err(|_| bad("source origin"))?;
    let offset: [f64; 2] = serde_json::from_value(mapping["pixel_offset_xy"].clone())
        .map_err(|_| bad("source offset"))?;
    let scale = mapping["pixels_per_source_unit"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or_else(|| bad("source scale"))?;
    if mapping["y_direction"] != "negative"
        || !region
            .iter()
            .chain(&origin)
            .chain(&offset)
            .all(|v| v.is_finite())
        || region[0] >= region[2]
        || region[1] >= region[3]
    {
        return Err(bad("source mapping"));
    }
    let pin = crate::agent_loop::hash(&raw);
    let x = |p: usize| (origin[0] + (p as f64 - offset[0]) / scale).clamp(region[0], region[2]);
    let y = |p: usize| (origin[1] - (p as f64 - offset[1]) / scale).clamp(region[1], region[3]);
    Ok(suggest(&rgb,w,h).into_iter().filter_map(|(r,e)|{
   let q=[x(r[0]),y(r[3]),x(r[2]),y(r[1])]; (q[0]<q[2]&&q[1]<q[3]).then(||json!({"pixel_bounds":r,"region_xy":q,"parent_region_xy":region,"parent_native_png_sha256":pin,"query_evidence":e,"parent_must_be_retained":true,"automatic_render_recommended":false,"split_verified":false,"sheet_completeness_verified":false,"role_verified":false,"measurement_verified":false,"next_action":"Optional cad_region visual or source_annotations/source_curves query; cross-check titles, layers, blocks and nearby geometry with the retained parent."}))
 }).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_frame_crossing_line_and_crowded_views_are_advisory() {
        let (w, h) = (240, 120);
        let mut rgb = vec![255; w * h * 3];
        let mut set = |x, y| {
            let i = (y * w + x) * 3;
            rgb[i..i + 3].fill(0);
        };
        // Two unframed line-rich diagrams with one actual crossing auxiliary line.
        for x in 12..90 {
            for y in 12..105 {
                if x % 7 == 0 || y % 9 == 0 {
                    set(x, y)
                }
            }
        }
        for x in 148..228 {
            for y in 15..108 {
                if x % 7 == 0 || y % 9 == 0 {
                    set(x, y)
                }
            }
        }
        for x in 12..228 {
            set(x, 59)
        }
        let a = suggest(&rgb, w, h);
        assert!(a.iter().any(|(_, v)| v["kind"] == "low_ink_density_overlap"
            && v["nonwhite_pixels_in_valley"].as_u64().unwrap() > 0));
        // Dense touching visual material, intentionally no separator. Only generic
        // overlapping navigation windows, not a claim of two independent sheets.
        let dense = vec![0; w * h * 3];
        let b = suggest(&dense, w, h);
        assert_eq!(b.len(), 2);
        assert!(b
            .iter()
            .all(|(_, v)| v["kind"] == "overlapping_navigation_only"));
        for y in 0..h {
            for x in 0..w {
                assert!(b
                    .iter()
                    .any(|(r, _)| r[0] <= x && x < r[2] && r[1] <= y && y < r[3]));
            }
        }
    }
    #[test]
    #[ignore = "actual local retained native source PNGs; no model"]
    fn actual_advisory_source_ink() {
        let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_INK_BUNDLE").unwrap());
        let m: Value = serde_json::from_slice(
            &std::fs::read(root.join("sheet-reference-bundle.json")).unwrap(),
        )
        .unwrap();
        let mut out = Vec::new();
        for r in m["untitled_navigation_candidates"].as_array().unwrap() {
            let q = &r["projection"];
            let path = root.join(q["path"].as_str().unwrap());
            assert_eq!(
                crate::agent_loop::hash(&std::fs::read(&path).unwrap()),
                q["native_png_sha256"]
            );
            let children = suggest_ambiguous_ink_rois(
                &path,
                &q["pixel_mapping"],
                serde_json::from_value(q["region_xy"].clone()).unwrap(),
            )
            .unwrap();
            assert!(children.iter().all(|c| c["parent_must_be_retained"] == true
                && c["split_verified"] == false
                && c["automatic_render_recommended"] == false));
            out.push(json!({"candidate_id":r["candidate_id"],"children":children}));
        }
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(std::env::var_os("TOMOAI_INK_OUTPUT").unwrap())
            .unwrap()
            .write_all(&serde_json::to_vec_pretty(&out).unwrap())
            .unwrap();
    }
}
