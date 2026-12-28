use crate::{
    pitched_plate::{Height, TopPlane},
    profile_prism::Outline,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

/// Explicit construction contract. Existing carriers retain strict stock split
/// by default. The new mode requires a carrier supporting the new native command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstructionMode {
    #[default]
    StrictStockSplit,
    NativeProfileToPlane,
}
impl ConstructionMode {
    pub(crate) fn is_strict(&self) -> bool {
        *self == Self::StrictStockSplit
    }
}
pub(crate) fn mode_schema() -> Value {
    json!({"type":"string","enum":["strict_stock_split","native_profile_to_plane"],"description":"Optional, default strict_stock_split. Native_profile_to_plane requires a native carrier explicitly supporting extrude_profile_to_plane; the declared nominal source dimensions are preserved with native model-tolerance charts. No automatic fallback or snapping."})
}
pub(crate) fn schema() -> Value {
    let mut s = crate::pitched_plate::schema();
    s["description"] = json!("Three actual non-collinear local [x,y,z] mm points define the sloping top relative to the flat bottom origin. All footprint corners must be above the bottom; one affine plane only.");
    s
}
pub(crate) fn bounds(
    origin: [i64; 3],
    outline: Outline,
    p: TopPlane,
) -> Result<([i128; 3], [i128; 3])> {
    let h = Height::from_points(p, [0; 3])?;
    let mut lo = [i128::MAX, i128::MAX, origin[2] as i128];
    let mut hi = [i128::MIN; 3];
    for &[x, y] in outline.slice() {
        let z = h.at(x, y);
        if z <= 0 {
            return Err(bad(
                "sloped column top must be strictly above flat bottom at every footprint vertex",
            ));
        }
        let ceil = z.div_euclid(h.d) + i128::from(z.rem_euclid(h.d) != 0);
        let q = [
            x as i128 + origin[0] as i128,
            y as i128 + origin[1] as i128,
            ceil + origin[2] as i128,
        ];
        for i in 0..2 {
            lo[i] = lo[i].min(q[i]);
        }
        for i in 0..3 {
            hi[i] = hi[i].max(q[i]);
        }
    }
    Ok((lo, hi))
}
pub(crate) fn points(outline: Outline, p: TopPlane) -> Result<Vec<[f64; 3]>> {
    bounds([0; 3], outline, p)?;
    let h = Height::from_points(p, [0; 3])?;
    Ok([false, true]
        .into_iter()
        .flat_map(|top| {
            outline.slice().iter().map(move |&[x, y]| {
                [
                    x as f64 / 1000.,
                    y as f64 / 1000.,
                    if top { h.mm_f64(x, y) / 1000. } else { 0. },
                ]
            })
        })
        .collect())
}
/// Integral of an affine height over each exact fan triangle. The centroid
/// height is the arithmetic mean of its three vertices, not a bounding box.
pub(crate) fn volume(outline: Outline, p: TopPlane) -> Result<(i128, i128)> {
    let h = Height::from_points(p, [0; 3])?;
    let v = outline.slice();
    let a = v[0];
    let mut n = 0i128;
    for w in v[1..].windows(2) {
        let [b, c] = [w[0], w[1]];
        let area = ((b[0] - a[0]) as i128 * (c[1] - a[1]) as i128
            - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128)
            .abs();
        let z = h.at(a[0], a[1]) + h.at(b[0], b[1]) + h.at(c[0], c[1]);
        n = n
            .checked_add(
                area.checked_mul(z)
                    .ok_or_else(|| bad("column volume integer overflow"))?,
            )
            .ok_or_else(|| bad("column volume integer overflow"))?;
    }
    Ok((
        n,
        6_000_000_000i128
            .checked_mul(h.d)
            .ok_or_else(|| bad("column volume integer overflow"))?,
    ))
}
fn xyz(v: [f64; 3]) -> Value {
    json!({"x":v[0],"y":v[1],"z":v[2]})
}
fn unit(v: [f64; 3]) -> [f64; 3] {
    let d = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / d)
}
pub(crate) fn commands(
    id: &str,
    origin: [i64; 3],
    outline: Outline,
    p: TopPlane,
    mode: ConstructionMode,
) -> Result<Vec<Value>> {
    let (_, hi) = bounds([0; 3], outline, p)?;
    bounds(origin, outline, p)?;
    volume(outline, p)?;
    // Use a private rectangular or convex vertical stock in the final body's
    // local chart. Split above every footprint point and discard only upper half.
    let height = (hi[2] + 1) as f64 / 1000.;
    let key = crate::agent_loop::hash(id.as_bytes());
    let stock = format!("slope-stock:{}", &key[..32]);
    let upper = format!("slope-upper:{}", &key[..32]);
    let v = outline.slice();
    let ring=(0..v.len()).map(|i|json!({"kind":"line","start":v[i].map(|x|x as f64/1000.),"end":v[(i+1)%v.len()].map(|x|x as f64/1000.)})).collect::<Vec<_>>();
    if mode == ConstructionMode::NativeProfileToPlane {
        let mut out = vec![
            json!({"type":"extrude_profile_to_plane","id":id,"profile":{"frame":{"origin":xyz([0.;3]),"x_axis":xyz([1.,0.,0.]),"y_axis":xyz([0.,1.,0.]),"normal":xyz([0.,0.,1.])},"outer":ring,"holes":[]},"direction":xyz([0.,0.,1.]),"target_points":p.map(|q|xyz(q.map(|v|v as f64/1000.)))}),
        ];
        if origin != [0; 3] {
            out.push(json!({"type":"move","body":id,"world_displacement":xyz(origin.map(|v|v as f64/1000.))}));
        }
        return Ok(out);
    }
    let h = Height::from_points(p, [0; 3])?;
    let sx = h.a as f64 / h.d as f64;
    let sy = h.b as f64 / h.d as f64;
    let u = unit([1., 0., sx]);
    let n = unit([-sx, -sy, 1.]);
    let y = [
        n[1] * u[2] - n[2] * u[1],
        n[2] * u[0] - n[0] * u[2],
        n[0] * u[1] - n[1] * u[0],
    ];
    let mut out = vec![
        json!({"type":"extrude_profile_options","id":stock,"profile":{"frame":{"origin":xyz([0.;3]),"x_axis":xyz([1.,0.,0.]),"y_axis":xyz([0.,1.,0.]),"normal":xyz([0.,0.,1.])},"outer":ring,"holes":[]},"direction":xyz([0.,0.,1.]),"distance":height,"both_sides":false}),
        json!({"type":"split_plane","body":stock,"local_plane":{"origin":xyz(p[0].map(|c|c as f64/1000.)),"x_axis":xyz(u),"y_axis":xyz(y),"normal":xyz(n)},"negative_body":id,"positive_body":upper,"section_face":"roof-datum"}),
        json!({"type":"remove_batch","targets":[{"kind":"entity","id":upper}]}),
    ];
    if origin != [0; 3] {
        out.push(json!({"type":"move","body":id,"world_displacement":xyz(origin.map(|c|c as f64/1000.))}));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"column-test","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[166,166,166]}],"prototypes":[{"key":"column","extent_mm":[3000,2000,4000],"parts":[
        {"key":"a","role":"pilotis","material":"concrete","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic explicit test slope datum","shape":{"kind":"sloped_column_prism","origin_mm":[0,0,0],"outline_mm":[[0,0],[1000,0],[1000,1000],[0,1000]],"top_plane_mm":[[0,0,2000],[1000,0,2500],[0,1000,2250]]}},
        {"key":"b","role":"pilotis","material":"concrete","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic adjacent column sharing XY edge and top plane","shape":{"kind":"sloped_column_prism","origin_mm":[1000,0,0],"outline_mm":[[0,0],[1000,0],[750,1000],[0,1000]],"top_plane_mm":[[0,0,2500],[1000,0,3000],[0,1000,2750]]}}
        ],"protected_voids":[]}],"instances":[{"key":"columns","prototype":"column","group":"level","origin_mm":[1250,450,2800]}]})
    }
    #[test]
    fn adjacent_sloped_columns_prepare_shared_edge() {
        let r = request();
        let p = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&r).unwrap(),
        )
        .unwrap();
        assert_eq!(p["native_bodies"].as_array().unwrap().len(), 2);
    }
    #[test]
    #[ignore = "actual pinned native CLI"]
    fn actual_mcp_sloped_columns() {
        actual(request());
    }
    #[test]
    #[ignore = "actual pinned profile-to-plane native CLI"]
    fn actual_mcp_sloped_columns_native_plane() {
        let mut r = request();
        let shapes = r["prototypes"][0]["parts"].as_array_mut().unwrap();
        for p in shapes.iter_mut() {
            p["shape"]["construction_mode"] = json!("native_profile_to_plane");
        }
        shapes[1]["shape"]["outline_mm"][2][0] = json!(800);
        actual(r);
    }
    fn actual(request: Value) {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SLOPED_COLUMN_OUT").unwrap());
        let mut mcp = crate::mcp::LocalAgentMcp::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-sloped-column-proof","version":"1"}}})).unwrap(),deadline).unwrap();
        mcp.exchange(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )
        .unwrap();
        let reply=mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":request}})).unwrap(),deadline).unwrap().unwrap();
        let env: Value = serde_json::from_slice(&reply).unwrap();
        assert_ne!(env["result"]["isError"], true, "{env}");
        let result=crate::reference_runner::run_agent_draft(&env["result"]["structuredContent"],&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out).unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["actual_occurrence_bounds_checked"], 2);
        let solids = result["geometry"]["actual_solids"].as_array().unwrap();
        assert_eq!(solids.len(), 2);
        assert!(solids
            .iter()
            .all(|s| s["vertices"] == 8 && s["edges"] == 12 && s["faces"] == 6));
    }
}
