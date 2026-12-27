//! Image-derived source navigation only; no semantic sheet, dimension or geometry claim.
use crate::types::{ErrorCode, Fault, Result};
use serde_json::{json, Value};
use std::path::Path;

type Rect = [usize; 4]; // half-open raster bounds
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
struct Ink<'a> {
    w: usize,
    rgb: &'a [u8],
}
impl Ink<'_> {
    fn occupied(&self, x: usize, y: usize) -> bool {
        self.rgb[(y * self.w + x) * 3..(y * self.w + x) * 3 + 3]
            .iter()
            .any(|v| *v != 255)
    }
    fn bbox(&self, r: Rect) -> Option<Rect> {
        let mut b = [r[2], r[3], r[0], r[1]];
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                if self.occupied(x, y) {
                    b[0] = b[0].min(x);
                    b[1] = b[1].min(y);
                    b[2] = b[2].max(x + 1);
                    b[3] = b[3].max(y + 1);
                }
            }
        }
        (b[0] < b[2] && b[1] < b[3]).then_some(b)
    }
    fn split(&self, scope: Rect, history: &[Value], out: &mut Vec<(Rect, Rect, Vec<Value>)>) {
        let Some(b) = self.bbox(scope) else {
            return;
        };
        let [x0, y0, x1, y1] = b;
        let w = x1 - x0;
        let h = y1 - y0;
        let min_gap = 10.max(w.min(h).div_ceil(40));
        let mut best: Option<(usize, usize, usize, usize, Rect, Rect)> = None;
        {
            // Each admissible split leaves substantial occupied ink on both sides.
            // The half-open children strictly shrink by at least the minimum
            // side span, so recursion terminates without a fixed depth cap.
            for axis in 0..2 {
                let n = if axis == 0 { w } else { h };
                let cross = if axis == 0 { h } else { w };
                let mut busy = vec![false; n];
                for y in y0..y1 {
                    for x in x0..x1 {
                        if self.occupied(x, y) {
                            busy[if axis == 0 { x - x0 } else { y - y0 }] = true;
                        }
                    }
                }
                let mut i = 0;
                while i < n {
                    if busy[i] {
                        i += 1;
                        continue;
                    }
                    let a = i;
                    while i < n && !busy[i] {
                        i += 1
                    }
                    let z = i;
                    if z - a < min_gap || a.min(n - z) < 24.max((9 * n).div_ceil(100)) {
                        continue;
                    }
                    let (l, r) = if axis == 0 {
                        ([x0, y0, x0 + a, y1], [x0 + z, y0, x1, y1])
                    } else {
                        ([x0, y0, x1, y0 + a], [x0, y0 + z, x1, y1])
                    };
                    let Some(bl) = self.bbox(l) else { continue };
                    let Some(br) = self.bbox(r) else { continue };
                    let span = |p: Rect| if axis == 0 { p[3] - p[1] } else { p[2] - p[0] };
                    if 2 * span(bl) < cross || 2 * span(br) < cross {
                        continue;
                    }
                    if best.as_ref().is_none_or(|old| z - a > old.0) {
                        best = Some((z - a, axis, a, z, l, r))
                    }
                }
            }
        }
        if let Some((gap, axis, a, z, l, r)) = best {
            // The band spans the entire current occupied box and has no non-white pixel.
            let band = if axis == 0 {
                [x0 + a, y0, x0 + z, y1]
            } else {
                [x0, y0 + a, x1, y0 + z]
            };
            let mut next = history.to_vec();
            next.push(json!({"axis":axis,"pixel_bounds":band,"white_band_width_px":gap,"occupied_parent_pixel_bounds":b}));
            // Split at the center of the blank band, preserving context margins and
            // never bisecting any observed source ink. Limit leaf padding to its own side.
            let mid = if axis == 0 {
                (l[2] + r[0]) / 2
            } else {
                (l[3] + r[1]) / 2
            };
            let (left, right) = if axis == 0 {
                (
                    [scope[0], scope[1], mid, scope[3]],
                    [mid, scope[1], scope[2], scope[3]],
                )
            } else {
                (
                    [scope[0], scope[1], scope[2], mid],
                    [scope[0], mid, scope[2], scope[3]],
                )
            };
            self.split(left, &next, out);
            self.split(right, &next, out);
        } else {
            out.push((scope, b, history.to_vec()))
        }
    }
}

/// Output only candidate navigation windows, never a measurement or semantic split.
/// Caller supplies a hash-verified native PNG and its own original source projection mapping.
pub(crate) fn split_untitled_native_ink(
    png_path: &Path,
    pixel_mapping: &Value,
    region: [f64; 4],
) -> Result<Vec<Value>> {
    let raw = crate::public_source_acquisition::bounded_file(png_path, 4 * 1024 * 1024)?;
    let (w, h, rgb) = crate::reference_input::decode(&raw)?;
    let origin: [f64; 2] = serde_json::from_value(pixel_mapping["source_origin_xy"].clone())
        .map_err(|_| bad("source pixel origin"))?;
    let offset: [f64; 2] = serde_json::from_value(pixel_mapping["pixel_offset_xy"].clone())
        .map_err(|_| bad("source pixel offset"))?;
    let scale = pixel_mapping["pixels_per_source_unit"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or_else(|| bad("source pixel scale"))?;
    if pixel_mapping["y_direction"] != "negative"
        || !origin
            .iter()
            .chain(&offset)
            .chain(&region)
            .all(|v| v.is_finite())
        || region[0] >= region[2]
        || region[1] >= region[3]
    {
        return Err(bad("source projection map invalid"));
    }
    let ink = Ink { w, rgb: &rgb };
    let mut leaves = Vec::new();
    ink.split([0, 0, w, h], &[], &mut leaves);
    let split = leaves.len() > 1;
    let pin = crate::agent_loop::hash(&raw);
    Ok(leaves.into_iter().map(|(scope,b,history)|{
        let pad=8;let bb=[b[0].saturating_sub(pad).max(scope[0]),b[1].saturating_sub(pad).max(scope[1]),(b[2]+pad).min(scope[2]),(b[3]+pad).min(scope[3])];
        let x=|p:usize|origin[0]+(p as f64-offset[0])/scale;
        let y=|p:usize|origin[1]-(p as f64-offset[1])/scale;
        let proposed=if split{[x(bb[0]).clamp(region[0],region[2]),y(bb[3]).clamp(region[1],region[3]),x(bb[2]).clamp(region[0],region[2]),y(bb[1]).clamp(region[1],region[3])]}else{region};
        json!({"pixel_bounds":if split{bb}else{[0,0,w,h]},"ink_pixel_bounds":b,"region_xy":proposed,"parent_region_xy":region,"parent_native_png_sha256":pin,"split_evidence":history,"separation_by_white_gutter":split,"role_verified":false,"sheet_completeness_verified":false,"measurement_verified":false,"scope":"native display ink navigation only; unseen source geometry or clipped strokes unknown"})
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual retained native source projections; local no model"]
    fn actual_untitled_native_ink() {
        let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_INK_BUNDLE").unwrap());
        let formal = root.join("reference-set.json").is_file();
        let filename = if formal {
            "reference-set.json"
        } else {
            "sheet-reference-bundle.json"
        };
        let m: Value =
            serde_json::from_slice(&std::fs::read(root.join(filename)).unwrap()).unwrap();
        let mut result = Vec::new();
        let index = std::env::var("TOMOAI_INK_CANDIDATE_INDEX")
            .ok()
            .map(|s| s.parse::<usize>().unwrap());
        let rows = if formal {
            &m["sheets"]
        } else {
            &m["untitled_navigation_candidates"]
        };
        for (i, r) in rows.as_array().unwrap().iter().enumerate() {
            if index.is_some_and(|x| x != i) {
                continue;
            }
            let q = if formal { r } else { &r["projection"] };
            let path = root.join(
                q[if formal { "image_path" } else { "path" }]
                    .as_str()
                    .unwrap(),
            );
            let native_pin = &q[if formal {
                "sha256"
            } else {
                "native_png_sha256"
            }];
            assert_eq!(
                crate::agent_loop::hash(&std::fs::read(&path).unwrap()),
                *native_pin
            );
            let children = split_untitled_native_ink(
                &path,
                &q["pixel_mapping"],
                serde_json::from_value(q["region_xy"].clone()).unwrap(),
            )
            .unwrap();
            for child in &children {
                assert_eq!(&child["parent_native_png_sha256"], native_pin);
                assert_eq!(child["sheet_completeness_verified"], false);
            }
            result.push(json!({"candidate_id":if formal{&r["sheet_id"]}else{&r["candidate_id"]},"count":children.len(),"children":children}));
        }
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_INK_OUTPUT").unwrap());
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
            .unwrap()
            .write_all(&serde_json::to_vec_pretty(&result).unwrap())
            .unwrap();
    }
}
