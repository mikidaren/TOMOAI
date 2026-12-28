//! Explicit interior rectangular aperture through a straight band of a closed orthogonal wall.
//! The model supplies a local box, never native topology IDs. The native stock
//! and its actual two side faces determine the command; there is no mesh or box assembly.
use crate::{
    planar_region::PlanarRegion,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SideOpening {
    pub through_axis: usize,
    pub origin_mm: [i64; 3],
    pub size_mm: [i64; 3],
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["through_axis","origin_mm","size_mm"],"properties":{"through_axis":{"enum":[0,1],"description":"Wall thickness crosses X or Y"},"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer"}},"size_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":1}}},"description":"One explicit interior window rough aperture in a closed orthogonal wall footprint. Coordinates local to shape origin. Strictly inside both vertical faces; ground-bound door uses straight-wall recipe."})
}
type Q = [i64; 2];
fn edges(r: &[Q]) -> impl Iterator<Item = (Q, Q)> + '_ {
    r.iter()
        .copied()
        .zip(r.iter().copied().cycle().skip(1))
        .take(r.len())
}
pub(crate) fn validate(
    axis: usize,
    profile: PlanarRegion,
    h: i64,
    o: SideOpening,
) -> Result<[(Q, Q); 2]> {
    let n = o.through_axis;
    let p = o.origin_mm;
    let s = o.size_mm;
    if axis != 2
        || n > 1
        || profile.ring_count() != 1
        || s.iter().any(|t| *t <= 0 || *t > 1 << 26)
        || p.iter().any(|t| t.unsigned_abs() > 1 << 26)
        || p[2] <= 0
        || p[2] + s[2] >= h
    {
        return Err(bad("side opening requires one closed orthogonal XY wall and an interior above-base rectangular aperture"));
    }
    let r = profile.ring(0);
    let t = 1 - n;
    let high: [i64; 3] = std::array::from_fn(|i| p[i] + s[i]);
    let mut pair = [None, None];
    for (a, b) in edges(r) {
        if a[0] != b[0] && a[1] != b[1] {
            return Err(bad(
                "side opening requires native orthogonal footprint chart",
            ));
        }
        if a[n] == b[n] && a[t].min(b[t]) < p[t] && a[t].max(b[t]) > high[t] {
            for (i, c) in [p[n], high[n]].into_iter().enumerate() {
                if a[n] == c {
                    if pair[i].replace((a, b)).is_some() {
                        return Err(bad("side opening matches multiple boundary edges"));
                    }
                }
            }
        }
        if a[n].min(b[n]) < high[n]
            && a[n].max(b[n]) > p[n]
            && a[t].min(b[t]) < high[t]
            && a[t].max(b[t]) > p[t]
        {
            return Err(bad("third footprint boundary crosses side aperture"));
        }
    }
    let [Some(a), Some(b)] = pair else {
        return Err(bad(
            "rough opening must span two actual footprint edges with side piers",
        ));
    };
    // The normalized CCW footprint has material left of each edge. Both
    // boundaries must face the requested interior band, not an exterior gap.
    let outward =
        |e: (Q, Q)| -> [i64; 2] { [(e.1[1] - e.0[1]).signum(), (e.0[0] - e.1[0]).signum()] };
    if outward(a)[n] != -1 || outward(b)[n] != 1 {
        return Err(bad(
            "rough opening crosses exterior, not solid wall material",
        ));
    }
    Ok([a, b])
}
fn point(v: &Value) -> Option<[f64; 3]> {
    Some([v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?])
}
fn m(p: [i64; 3]) -> [f64; 3] {
    p.map(|v| v as f64 / 1000.)
}
pub(crate) fn bind(body: &Value, profile: PlanarRegion, h: i64, o: SideOpening) -> Result<Value> {
    let pair = validate(2, profile, h, o)?;
    let mut faces = Vec::new();
    for (a, b) in pair {
        let u = [(b[0] - a[0]).signum(), (b[1] - a[1]).signum(), 0];
        let v = [0., 0., 1.];
        let frame_o = m([a[0], a[1], 0]);
        let uf = u.map(|k| k as f64);
        let rows = body["faces"]
            .as_array()
            .ok_or_else(|| bad("native side face table"))?;
        let matched = rows
            .iter()
            .filter(|f| {
                f["surface"]["kind"] == "plane"
                    && point(&f["surface"]["frame"]["origin"]) == Some(frame_o)
                    && point(&f["surface"]["frame"]["x_axis"]) == Some(uf)
                    && point(&f["surface"]["frame"]["y_axis"]) == Some(v)
            })
            .collect::<Vec<_>>();
        if matched.len() != 1 {
            return Err(bad("actual canonical stock side face not unique"));
        }
        faces.push((matched[0], a, u));
    }
    let (entry, a, u) = faces[0];
    let n = o.through_axis;
    let t = 1 - n;
    let p = o.origin_mm;
    let s = o.size_mm;
    let x = (p[t] - a[t]) * u[t];
    let y = (p[t] + s[t] - a[t]) * u[t];
    let l = x.min(y);
    let r = x.max(y);
    Ok(
        json!({"type":"cut_planar_wall_opening_mm","body":body["id"],"entry_face":entry["id"],"exit_face":faces[1].0["id"],"profile_mm":[[l,p[2]],[r,p[2]],[r,p[2]+s[2]],[l,p[2]+s[2]]],"new_outer_rim":"side-window-rough-rim"}),
    )
}
/// Every expected native closed-boundary ring is represented by its exact nominal
/// XYZ corners. A cut has two inner rings and four reveal faces, not extra solids.
pub(crate) fn expected_rings(
    profile: PlanarRegion,
    h: i64,
    o: SideOpening,
) -> Result<Vec<(Vec<[i64; 3]>, Vec<Vec<[i64; 3]>>)>> {
    let pair = validate(2, profile, h, o)?;
    let r = profile.ring(0);
    let n = o.through_axis;
    let t = 1 - n;
    let rings_at = |side: i64| {
        [[0, 0], [1, 0], [1, 1], [0, 1]]
            .map(|[a, b]| {
                let mut q = o.origin_mm;
                q[n] = side;
                q[t] += a * o.size_mm[t];
                q[2] += b * o.size_mm[2];
                q
            })
            .to_vec()
    };
    let sides = [
        rings_at(o.origin_mm[n]),
        rings_at(o.origin_mm[n] + o.size_mm[n]),
    ];
    let mut out = vec![
        (r.iter().map(|p| [p[0], p[1], 0]).collect(), vec![]),
        (r.iter().map(|p| [p[0], p[1], h]).collect(), vec![]),
    ];
    for (a, b) in edges(r) {
        let mut holes = vec![];
        for i in 0..2 {
            if (a, b) == pair[i] {
                holes.push(sides[i].clone())
            }
        }
        out.push((
            vec![
                [a[0], a[1], 0],
                [b[0], b[1], 0],
                [b[0], b[1], h],
                [a[0], a[1], h],
            ],
            holes,
        ));
    }
    for i in 0..4 {
        let j = (i + 1) % 4;
        out.push((
            vec![sides[0][i], sides[0][j], sides[1][j], sides[1][i]],
            vec![],
        ))
    }
    Ok(out)
}
