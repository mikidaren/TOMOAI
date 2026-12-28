//! Planar sloping plate with a retained three-point height datum. Vertical
//! thickness is explicit; no inferred roof shape, no subdivision or mesh.
use crate::{
    planar_region::PlanarRegion,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
pub(crate) type TopPlane = [[i64; 3]; 3];
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
pub(crate) fn schema() -> Value {
    json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-1000000000,"maximum":1000000000}},"description":"Three non-collinear XY source points [x,y,z] in local integer mm defining the actual top roof plane. profile XY rings project onto this plane; depth_mm is vertical thickness downwards. Use one part per planar slope."})
}
fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let c = a % b;
        a = b;
        b = c;
    }
    a
}
#[derive(Clone, Copy)]
pub(crate) struct Height {
    pub a: i128,
    pub b: i128,
    pub d: i128,
    pub c: i128,
}
impl Height {
    pub(crate) fn from_points(p: TopPlane, origin: [i64; 3]) -> Result<Self> {
        if p.iter().flatten().any(|v| v.unsigned_abs() > 1_000_000_000) {
            return Err(bad("top plane coordinates outside nominal mm domain"));
        }
        let diff = |a: [i64; 3], b: [i64; 3]| -> [i128; 3] {
            std::array::from_fn(|i| i128::from(a[i]) - i128::from(b[i]))
        };
        let u = diff(p[1], p[0]);
        let v = diff(p[2], p[0]);
        let mut n: [i128; 3] = std::array::from_fn(|i| {
            u[(i + 1) % 3] * v[(i + 2) % 3] - u[(i + 2) % 3] * v[(i + 1) % 3]
        });
        if n[2] == 0 {
            return Err(bad(
                "top plane must be nonvertical and defined by three non-collinear XY points",
            ));
        }
        if n[2] < 0 {
            n = n.map(|v| -v)
        }
        let g = gcd(gcd(n[0], n[1]), n[2]);
        n = n.map(|v| v / g);
        let a = -n[0];
        let b = -n[1];
        let d = n[2];
        let c = d * (p[0][2] as i128 + origin[2] as i128)
            - a * (p[0][0] as i128 + origin[0] as i128)
            - b * (p[0][1] as i128 + origin[1] as i128);
        Ok(Self { a, b, d, c })
    }
    pub(crate) fn at(self, x: i64, y: i64) -> i128 {
        self.a * x as i128 + self.b * y as i128 + self.c
    }
    pub(crate) fn mm_f64(self, x: i64, y: i64) -> f64 {
        self.at(x, y) as f64 / self.d as f64
    }
    pub(crate) fn constant(z: i64) -> Self {
        Self {
            a: 0,
            b: 0,
            d: 1,
            c: z as i128,
        }
    }
    pub(crate) fn lower(self, depth: i64) -> Self {
        Self {
            c: self.c - depth as i128 * self.d,
            ..self
        }
    }
}
pub(crate) fn bounds(
    origin: [i64; 3],
    profile: PlanarRegion,
    p: TopPlane,
    depth: i64,
) -> Result<([i128; 3], [i128; 3])> {
    if depth <= 0 || depth > 1_000_000_000 {
        return Err(bad("positive vertical plate thickness required"));
    }
    let plane = Height::from_points(p, origin)?;
    let mut lo = [i128::MAX; 3];
    let mut hi = [i128::MIN; 3];
    for q in profile.ring(0) {
        let x = q[0]
            .checked_add(origin[0])
            .ok_or_else(|| bad("roof x overflow"))?;
        let y = q[1]
            .checked_add(origin[1])
            .ok_or_else(|| bad("roof y overflow"))?;
        let z = plane.at(x, y);
        let floor = z.div_euclid(plane.d);
        let ceil = floor + if z.rem_euclid(plane.d) == 0 { 0 } else { 1 };
        for i in 0..3 {
            lo[i] = lo[i].min([x as i128, y as i128, floor - depth as i128][i]);
            hi[i] = hi[i].max([x as i128, y as i128, ceil][i]);
        }
    }
    Ok((lo, hi))
}
/// Compare affine heights exactly at all four corners of the common XY
/// envelope. GCD cancellation and checked multiplication avoid integer overflow.
pub(crate) fn ordered(
    a: Height,
    b: Height,
    lo: [i64; 2],
    hi: [i64; 2],
    strict: bool,
) -> Result<bool> {
    let g = gcd(a.d, b.d);
    let (ad, bd) = (a.d / g, b.d / g);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            let l = a
                .at(x, y)
                .checked_mul(bd)
                .ok_or_else(|| bad("roof plane exact comparison integer overflow"))?;
            let r = b
                .at(x, y)
                .checked_mul(ad)
                .ok_or_else(|| bad("roof plane exact comparison integer overflow"))?;
            if if strict { l >= r } else { l > r } {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn xyz(v: [f64; 3]) -> Value {
    json!({"x":v[0],"y":v[1],"z":v[2]})
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|v| v / n)
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
pub(crate) fn points(profile: PlanarRegion, p: TopPlane, depth: i64) -> Result<Vec<[f64; 3]>> {
    let z = Height::from_points(p, [0; 3])?;
    let top = profile
        .all_vertices()
        .iter()
        .map(|q| {
            [
                q[0] as f64 / 1000.,
                q[1] as f64 / 1000.,
                z.mm_f64(q[0], q[1]) / 1000.,
            ]
        })
        .collect::<Vec<_>>();
    let bottom = top
        .iter()
        .map(|v| [v[0], v[1], v[2] - depth as f64 / 1000.])
        .collect::<Vec<_>>();
    Ok(top.into_iter().chain(bottom).collect())
}
pub(crate) fn commands(
    id: &str,
    origin: [i64; 3],
    profile: PlanarRegion,
    p: TopPlane,
    depth: i64,
) -> Result<Vec<Value>> {
    bounds(origin, profile, p, depth)?;
    let z = Height::from_points(p, [0; 3])?;
    let o = p[0].map(|v| v as f64 / 1000.);
    let sx = z.a as f64 / z.d as f64;
    let sy = z.b as f64 / z.d as f64;
    let u = unit([1., 0., sx]);
    let n = unit([-sx, -sy, 1.]);
    let v = unit(cross(n, u));
    let ring = |r: &[[i64; 2]]| {
        let uv = r
            .iter()
            .map(|q| {
                let w = [
                    q[0] as f64 / 1000. - o[0],
                    q[1] as f64 / 1000. - o[1],
                    z.mm_f64(q[0], q[1]) / 1000. - o[2],
                ];
                [dot(w, u), dot(w, v)]
            })
            .collect::<Vec<_>>();
        (0..uv.len())
            .map(|i| json!({"kind":"line","start":uv[i],"end":uv[(i+1)%uv.len()]}))
            .collect::<Vec<_>>()
    };
    let mut out = vec![
        json!({"type":"extrude_profile","id":id,"profile":{"frame":{"origin":xyz(o),"x_axis":xyz(u),"y_axis":xyz(v),"normal":xyz(n)},"outer":ring(profile.ring(0)),"holes":(1..profile.ring_count()).map(|i|ring(profile.ring(i))).collect::<Vec<_>>()},"displacement":xyz([0.,0.,-depth as f64/1000.])}),
    ];
    if origin != [0; 3] {
        out.push(json!({"type":"move","body":id,"world_displacement":xyz(origin.map(|v|v as f64/1000.))}));
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn part(key: &str, outer: Value, holes: Value, plane: TopPlane, thickness: i64) -> Value {
        json!({"key":key,"role":"roof","material":"roofing","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic explicit roof slope test datum, not inferred source","shape":{"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":{"outer_mm":outer,"holes_mm":holes},"top_plane_mm":plane,"depth_mm":thickness}})
    }
    fn request(parts: Vec<Value>) -> Value {
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"roof-test","evidence":{"kind":"explicit_concept"},"materials":[{"key":"roofing","rgb":[136,90,70]}],"prototypes":[{"key":"roof","extent_mm":[8000,6000,6000],"parts":parts,"protected_voids":[]}],"instances":[{"key":"roof-a","prototype":"roof","group":"roof-level","origin_mm":[1250,450,2800]}]})
    }
    fn single() -> Value {
        request(vec![part(
            "single",
            json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]]),
            json!([[[2000, 1000], [2000, 2000], [3000, 2000], [3000, 1000]]]),
            [[0, 0, 2500], [6000, 0, 5500], [0, 4000, 2500]],
            250,
        )])
    }
    fn gable() -> Value {
        request(vec![
            part(
                "south",
                json!([[0, 0], [4000, 0], [4000, 6000], [0, 6000]]),
                json!([]),
                [[0, 0, 2400], [4000, 0, 4400], [0, 6000, 2400]],
                200,
            ),
            part(
                "north",
                json!([[4000, 0], [8000, 0], [8000, 6000], [4000, 6000]]),
                json!([]),
                [[4000, 0, 4400], [8000, 0, 2400], [4000, 6000, 4400]],
                200,
            ),
        ])
    }
    #[test]
    fn shared_ridge_and_hole_plan() {
        for r in [single(), gable()] {
            let p = crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&r).unwrap(),
            )
            .unwrap();
            assert_eq!(
                p["native_bodies"].as_array().unwrap().len(),
                r["prototypes"][0]["parts"].as_array().unwrap().len()
            );
        }
    }
    #[test]
    #[ignore = "actual pinned native CLI"]
    fn actual_mcp_pitched_plate_and_gable() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_PITCHED_ROOF_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, req) in [single(), gable()].into_iter().enumerate() {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-pitched-roof-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":req}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let result=crate::reference_runner::run_agent_draft(&env["result"]["structuredContent"],&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out.join(format!("roof-{i}"))).unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            assert_eq!(result["actual_occurrence_bounds_checked"], i + 1);
            let solids = result["geometry"]["actual_solids"].as_array().unwrap();
            if i == 0 {
                assert_eq!(solids[0]["inner_rings_per_cap"], 1);
                assert_eq!(solids[0]["volume_m3"]["numerator"], "11500000000");
            } else {
                assert!(solids.iter().all(|v| v["inner_rings_per_cap"] == 0
                    && v["volume_m3"]["numerator"] == "9600000000"));
            }
        }
    }
}
