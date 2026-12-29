//! Typed cardinal-chart profile swept to an explicit affine plane. The native
//! carrier owns the BRep; planning retains exact nominal region and height.
use crate::{
    pitched_plate::{Height, TopPlane},
    planar_region::PlanarRegion,
    profile_prism,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
pub(crate) fn chart<T: Copy>(v: [T; 3], axes: [usize; 3]) -> [T; 3] {
    axes.map(|i| v[i])
}
fn world<T: Copy>(v: [T; 3], axes: [usize; 3]) -> [T; 3] {
    let mut out = v;
    for k in 0..3 {
        out[axes[k]] = v[k];
    }
    out
}
pub(crate) fn interval(
    origin: [i64; 3],
    axis: usize,
    direction: i8,
    profile: PlanarRegion,
    p: TopPlane,
) -> Result<(Height, Height)> {
    let axes = profile_prism::axes(axis)?;
    if direction != 1 && direction != -1 {
        return Err(bad(
            "profile-to-plane direction must be +1 or -1 along the profile axis",
        ));
    }
    let local = Height::from_points(p.map(|q| chart(q, axes)), [0; 3])?;
    if profile
        .ring(0)
        .iter()
        .any(|q| local.at(q[0], q[1]) * i128::from(direction) <= 0)
    {
        return Err(bad(
            "target plane must lie strictly forward over the whole source footprint",
        ));
    }
    let o = chart(origin, axes);
    let target = Height::from_points(p.map(|q| chart(q, axes)), o)?;
    let base = Height::constant(o[2]);
    Ok(if direction == 1 {
        (target, base)
    } else {
        (base, target)
    })
}
pub(crate) fn bounds(
    origin: [i64; 3],
    axis: usize,
    direction: i8,
    profile: PlanarRegion,
    p: TopPlane,
) -> Result<([i128; 3], [i128; 3])> {
    let axes = profile_prism::axes(axis)?;
    let (top, bottom) = interval(origin, axis, direction, profile, p)?;
    let o = chart(origin, axes);
    let mut lo = [i128::MAX; 3];
    let mut hi = [i128::MIN; 3];
    for q in profile.ring(0) {
        let x = q[0]
            .checked_add(o[0])
            .ok_or_else(|| bad("profile x overflow"))?;
        let y = q[1]
            .checked_add(o[1])
            .ok_or_else(|| bad("profile y overflow"))?;
        let l = bottom.at(x, y).div_euclid(bottom.d);
        let a = top.at(x, y);
        let h = a.div_euclid(top.d) + i128::from(a.rem_euclid(top.d) != 0);
        for k in 0..3 {
            lo[k] = lo[k].min([x as i128, y as i128, l][k]);
            hi[k] = hi[k].max([x as i128, y as i128, h][k]);
        }
    }
    Ok((world(lo, axes), world(hi, axes)))
}
pub(crate) fn points(
    axis: usize,
    direction: i8,
    profile: PlanarRegion,
    p: TopPlane,
) -> Result<Vec<[f64; 3]>> {
    let axes = profile_prism::axes(axis)?;
    interval([0; 3], axis, direction, profile, p)?;
    let target = Height::from_points(p.map(|q| chart(q, axes)), [0; 3])?;
    Ok([false, true]
        .into_iter()
        .flat_map(|top| {
            profile.all_vertices().iter().map(move |q| {
                world(
                    [
                        q[0] as f64 / 1000.,
                        q[1] as f64 / 1000.,
                        if top {
                            target.mm_f64(q[0], q[1]) / 1000.
                        } else {
                            0.
                        },
                    ],
                    axes,
                )
            })
        })
        .collect())
}
/// Signed fan integration, including concave outer rings and clockwise holes.
pub(crate) fn volume(
    axis: usize,
    direction: i8,
    profile: PlanarRegion,
    p: TopPlane,
) -> Result<(i128, i128)> {
    interval([0; 3], axis, direction, profile, p)?;
    let axes = profile_prism::axes(axis)?;
    let h = Height::from_points(p.map(|q| chart(q, axes)), [0; 3])?;
    let mut sum = 0i128;
    for k in 0..profile.ring_count() {
        let r = profile.ring(k);
        let a = r[0];
        for w in r[1..].windows(2) {
            let [b, c] = [w[0], w[1]];
            let area = (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128
                - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128;
            let z =
                (h.at(a[0], a[1]) + h.at(b[0], b[1]) + h.at(c[0], c[1])) * i128::from(direction);
            sum = sum
                .checked_add(
                    area.checked_mul(z)
                        .ok_or_else(|| bad("profile-to-plane volume overflow"))?,
                )
                .ok_or_else(|| bad("profile-to-plane volume overflow"))?;
        }
    }
    if sum <= 0 {
        return Err(bad("profile-to-plane volume must be positive"));
    }
    Ok((
        sum,
        6_000_000_000i128
            .checked_mul(h.d)
            .ok_or_else(|| bad("profile-to-plane volume overflow"))?,
    ))
}
fn xyz(v: [f64; 3]) -> Value {
    json!({"x":v[0],"y":v[1],"z":v[2]})
}
/// Shared direct native mode used by the generic region and convex column.
pub(crate) fn native_commands(
    id: &str,
    origin: [i64; 3],
    axis: usize,
    direction: i8,
    rings: &[&[[i64; 2]]],
    p: TopPlane,
) -> Result<Vec<Value>> {
    let [u, v, n] = profile_prism::axes(axis)?;
    let unit = |a: usize| std::array::from_fn(|i| if i == a { 1. } else { 0. });
    let ring = |r: &[[i64; 2]]| {
        (0..r.len()).map(|i|json!({"kind":"line","start":r[i].map(|v|v as f64/1000.),"end":r[(i+1)%r.len()].map(|v|v as f64/1000.)})).collect::<Vec<_>>()
    };
    let mut out = vec![
        json!({"type":"extrude_profile_to_plane","id":id,"profile":{"frame":{"origin":xyz([0.;3]),"x_axis":xyz(unit(u)),"y_axis":xyz(unit(v)),"normal":xyz(unit(n))},"outer":ring(rings[0]),"holes":rings[1..].iter().map(|r|ring(r)).collect::<Vec<_>>()},"direction":xyz(unit(n).map(|x|x*f64::from(direction))),"target_points":p.map(|q|xyz(q.map(|v|v as f64/1000.)))}),
    ];
    if origin != [0; 3] {
        out.push(json!({"type":"move","body":id,"world_displacement":xyz(origin.map(|v|v as f64/1000.))}));
    }
    Ok(out)
}
pub(crate) fn commands(
    id: &str,
    origin: [i64; 3],
    axis: usize,
    direction: i8,
    profile: PlanarRegion,
    p: TopPlane,
) -> Result<Vec<Value>> {
    bounds(origin, axis, direction, profile, p)?;
    volume(axis, direction, profile, p)?;
    native_commands(
        id,
        origin,
        axis,
        direction,
        &(0..profile.ring_count())
            .map(|k| profile.ring(k))
            .collect::<Vec<_>>(),
        p,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"general-profile-to-plane","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[166,166,166]}],"prototypes":[{"key":"members","extent_mm":[6000,2000,2000],"parts":[
        {"key":"beam","role":"other","material":"concrete","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic source profile and plane; no inferred structural certification","shape":{"kind":"profile_to_plane_prism","origin_mm":[0,0,0],"axis":0,"direction":1,"profile":{"outer_mm":[[0,0],[1200,0],[1200,400],[500,400],[500,800],[0,800]],"holes_mm":[]},"target_plane_mm":[[2000,0,0],[2600,1200,0],[2200,0,800]]}},
        {"key":"apertured","role":"other","material":"concrete","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic explicit through hole and target plane","shape":{"kind":"profile_to_plane_prism","origin_mm":[4000,0,0],"axis":2,"direction":1,"profile":{"outer_mm":[[0,0],[2000,0],[2000,2000],[0,2000]],"holes_mm":[[[400,500],[400,1400],[1200,1400],[1200,500]]]},"target_plane_mm":[[0,0,1000],[2000,0,1400],[0,2000,1600]]}}
        ],"protected_voids":[]}],"instances":[{"key":"members-a","prototype":"members","group":"generic","origin_mm":[1250,450,2800]}]})
    }
    #[test]
    fn general_profile_to_plane_prepares_actual_source_regions() {
        let r = request();
        let p = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&r).unwrap(),
        )
        .unwrap();
        assert_eq!(p["native_bodies"].as_array().unwrap().len(), 2);
    }
    #[test]
    #[ignore = "actual pinned profile-to-plane native CLI"]
    fn actual_mcp_general_profile_to_plane() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_PROFILE_TO_PLANE_OUT").unwrap());
        let mut mcp = crate::mcp::LocalAgentMcp::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"generic-profile-plane-proof","version":"1"}}})).unwrap(),deadline).unwrap();
        mcp.exchange(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            deadline,
        )
        .unwrap();
        let reply=mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":request()}})).unwrap(),deadline).unwrap().unwrap();
        let env: Value = serde_json::from_slice(&reply).unwrap();
        assert_ne!(env["result"]["isError"], true, "{env}");
        let result=crate::reference_runner::run_agent_draft(&env["result"]["structuredContent"],&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out).unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["actual_occurrence_bounds_checked"], 2);
        let solids = result["geometry"]["actual_solids"].as_array().unwrap();
        assert_eq!(solids.len(), 2);
        assert!(solids
            .iter()
            .any(|s| s["vertices"] == 12 && s["edges"] == 18 && s["faces"] == 8));
        assert!(solids.iter().any(|s| s["vertices"] == 16
            && s["edges"] == 24
            && s["faces"] == 10
            && s["inner_rings_per_cap"] == 1));
    }
}
