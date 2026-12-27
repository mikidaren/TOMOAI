//! Match real decoded drawing labels to actual raster navigation regions.
//! A lexical/positional candidate, never a classified or registered sheet.
use serde_json::{json, Value};

fn xy(v: &Value) -> Option<[f64; 2]> {
    let a = [v.get(0)?.as_f64()?, v.get(1)?.as_f64()?];
    a.iter().all(|x| x.is_finite()).then_some(a)
}
fn bounds(v: &Value) -> Option<[f64; 4]> {
    let a: [f64; 4] = serde_json::from_value(v.clone()).ok()?;
    (a.iter().all(|x| x.is_finite()) && a[0] < a[2] && a[1] < a[3]).then_some(a)
}
fn distance(p: [f64; 2], b: [f64; 4]) -> f64 {
    let dx = (b[0] - p[0]).max(p[0] - b[2]).max(0.0);
    let dy = (b[1] - p[1]).max(p[1] - b[3]).max(0.0);
    dx.hypot(dy)
}
/// `projections` contains only host-retained actual native navigation indexes,
/// with parent bounds and encoded/native image pin. No model-provided bounds.
/// The output names original 1-based annotation rows in this tool receipt.
pub(crate) fn candidates(rows: &[Value], projections: &[Value], terms: &[String]) -> Value {
    let mut found = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let annotation = &row["decoded_annotation"];
        let Some(label) = annotation["decoded_display_text"].as_str() else {
            continue;
        };
        let Some(anchor) = xy(&annotation["source_world_anchor"]) else {
            continue;
        };
        let lower = label.to_lowercase();
        let lexical_matches = terms
            .iter()
            .filter(|t| lower.contains(&t.to_lowercase()))
            .count();
        let mut spatial = Vec::new();
        for projection in projections {
            let Some(parent) = bounds(&projection["region_xy"]) else {
                continue;
            };
            let Some(regions) = projection["navigation_regions"]["regions"].as_array() else {
                continue;
            };
            for nav in regions {
                let Some(b) = bounds(&nav["region_xy"]) else {
                    continue;
                };
                if b[0] < parent[0] || b[1] < parent[1] || b[2] > parent[2] || b[3] > parent[3] {
                    continue;
                }
                let diag = (b[2] - b[0]).hypot(b[3] - b[1]);
                let d = distance(anchor, b) / diag;
                if !d.is_finite() || d > 0.5 {
                    continue;
                }
                let a = (b[2] - b[0]) * (b[3] - b[1]);
                spatial.push((d, a, b, nav, projection));
            }
        }
        spatial.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| {
                    b.3["ink_pixels"]
                        .as_u64()
                        .unwrap_or(0)
                        .cmp(&a.3["ink_pixels"].as_u64().unwrap_or(0))
                })
        });
        let mut distinct = Vec::new();
        for (dist, _, b, nav, p) in spatial {
            if distinct
                .iter()
                .any(|r: &Value| r["navigation_region_xy"] == json!(b))
            {
                continue;
            }
            let crop = [
                b[0].min(anchor[0]),
                b[1].min(anchor[1]),
                b[2].max(anchor[0]),
                b[3].max(anchor[1]),
            ];
            distinct.push(json!({"navigation_region_xy":b,"suggested_crop_region_xy":crop,"anchor_relation":if dist==0.0{"inside_actual_region"}else{"near_actual_region"},"distance_over_region_diagonal":dist,"parent_region_xy":p["region_xy"],"parent_native_png_sha256":p["image_sha256"],"parent_cad_receipt_id":p["receipt_id"],"navigation_local_index":nav["local_index"],"ink_pixels":nav["ink_pixels"]}));
            if distinct.len() == 2 {
                break;
            }
        }
        found.push((lexical_matches,distinct.first().and_then(|v|v["distance_over_region_diagonal"].as_f64()).unwrap_or(f64::INFINITY),json!({"source_row_index":i+1,"source_handle_path_hex":row["source_handle_path_hex"],"raw_decoded_label":label,"raw_source_anchor_xy":anchor,"rank_keyword_matches":lexical_matches,"association":if distinct.is_empty(){"unknown_no_near_navigation_region"}else{"lexical_and_spatial_candidate"},"regions":distinct})));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
    let total = found.len();
    let chosen = found
        .into_iter()
        .take(16)
        .enumerate()
        .map(|(i, (_, _, mut v))| {
            v["rank"] = json!(i + 1);
            v
        })
        .collect::<Vec<_>>();
    json!({"candidates":chosen,"ranked_label_count":total,"omitted_ranked_labels":total-chosen.len(),"association_method":"actual decoded annotation anchor compared with actual connected-ink prior source navigation regions; rank keyword matches then normalized spatial distance; ties prefer the tighter actual containing region then visible ink; wider regions remain alternate candidates","semantic_role_verified":false,"measurement_verified":false,"automatic_selection":false,"drafting_allowed_without_candidate":true})
}
