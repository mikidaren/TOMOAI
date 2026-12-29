//! Isolated native authoring and archive certificate for bounded vertical analytic solids.
//! No geometry kernel, mesh, STEP carrier or caller-provided commands.
use crate::{
    agent_loop::hash,
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::{PI, TAU},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const CP_MAX: usize = crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES;
use crate::component_layout_analytic::{
    MAX_ANALYTIC_BODIES, MAX_ANALYTIC_OCCURRENCES, MAX_ANALYTIC_VOIDS,
    MAX_NATIVE_COMMANDS_PER_BATCH,
};
type V3 = [f64; 3];
const O: V3 = [0., 0., 0.];
const X: V3 = [1., 0., 0.];
const Y: V3 = [0., 1., 0.];
const Z: V3 = [0., 0., 1.];
const NY: V3 = [0., -1., 0.];
const NZ: V3 = [0., 0., -1.];

pub use crate::component_layout_analytic::AnalyticShape;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyticBody {
    pub id: String,
    pub shape: AnalyticShape,
}

fn fail(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unknown(s: &str) -> Fault {
    Fault::new(ErrorCode::Unknown, s)
}
fn need(ok: bool, s: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(fail(s))
    }
}
fn xy(v: &Value) -> Result<V3> {
    Ok([num(&v["x"])?, num(&v["y"])?, num(&v["z"])?])
}
fn num(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| fail("missing analytic scalar"))
}
fn vec(v: V3) -> Value {
    json!({"x":v[0],"y":v[1],"z":v[2]})
}
fn frame(origin: V3) -> Value {
    json!({"origin":vec(origin),"x_axis":vec(X),"y_axis":vec(Y),"normal":vec(Z)})
}
fn is_frame(v: &Value, o: V3, y: V3, n: V3) -> Result<bool> {
    Ok(xy(&v["origin"])? == o
        && xy(&v["x_axis"])? == X
        && xy(&v["y_axis"])? == y
        && xy(&v["normal"])? == n)
}
fn arr(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| fail("missing topology array"))
}
fn st(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| fail("missing topology ID"))
}
fn range(v: &Value, a: f64, b: f64) -> bool {
    v["min"].as_f64() == Some(a) && v["max"].as_f64() == Some(b)
}
// The native plane chart can compute its domain from a different floating
// expression than the pcurve endpoints. Only the new nominal planar path
// permits bounded roundoff here; original exact-grid proofs remain strict.
fn profile_chart_range(v: &Value, a: f64, b: f64, nominal: bool) -> bool {
    if !nominal {
        return range(v, a, b);
    }
    let same = |x: &Value, y: f64| {
        x.as_f64().is_some_and(|n| {
            n.is_finite()
                && y.is_finite()
                && (n - y).abs() <= 8.0 * f64::EPSILON * n.abs().max(y.abs()).max(1.0)
        })
    };
    same(&v["min"], a) && same(&v["max"], b)
}
fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, b':' | b'-' | b'_' | b'.'))
}
fn scalar(mm: i64) -> Result<f64> {
    if mm.unsigned_abs() > 1_000_000_000 || mm % 125 != 0 {
        Err(Fault::new(
            ErrorCode::Unsupported,
            "analytic native placement requires exactly representable 125 mm grid",
        ))
    } else {
        Ok(mm as f64 / 1000.)
    }
}
fn m3(mm: [i64; 3]) -> Result<V3> {
    Ok([scalar(mm[0])?, scalar(mm[1])?, scalar(mm[2])?])
}
fn dimensions(s: AnalyticShape) -> Result<(V3, V3, [f64; 2])> {
    let (o, d, r) = match s {
        AnalyticShape::RoundedCornerBandLoft { .. }
        | AnalyticShape::ProfilePrism { .. }
        | AnalyticShape::SimpleProfilePrism { .. }
        | AnalyticShape::ProfileToPlanePrism { .. }
        | AnalyticShape::SlopedColumnPrism { .. }
        | AnalyticShape::PlanarPlatePrism { .. }
        | AnalyticShape::RectangularLoft { .. } => {
            return Err(fail("profile has separate native compiler"));
        }
        AnalyticShape::RectPrism { origin_mm, size_mm } => (m3(origin_mm)?, m3(size_mm)?, [0., 0.]),
        AnalyticShape::DiskPrism {
            center_mm: [x, y],
            base_mm,
            height_mm,
            radius_mm,
        } => (
            m3([x, y, base_mm])?,
            [0., 0., scalar(height_mm)?],
            [0., scalar(radius_mm)?],
        ),
        AnalyticShape::RingPrism {
            center_mm: [x, y],
            base_mm,
            height_mm,
            inner_radius_mm,
            outer_radius_mm,
        } => (
            m3([x, y, base_mm])?,
            [0., 0., scalar(height_mm)?],
            [scalar(inner_radius_mm)?, scalar(outer_radius_mm)?],
        ),
    };
    let ok = match s {
        AnalyticShape::RoundedCornerBandLoft { .. }
        | AnalyticShape::ProfilePrism { .. }
        | AnalyticShape::SimpleProfilePrism { .. }
        | AnalyticShape::ProfileToPlanePrism { .. }
        | AnalyticShape::SlopedColumnPrism { .. }
        | AnalyticShape::PlanarPlatePrism { .. }
        | AnalyticShape::RectangularLoft { .. } => false,
        AnalyticShape::RectPrism { .. } => d.iter().all(|&x| x > 0.),
        AnalyticShape::DiskPrism { .. } => d[2] > 0. && r[1] > 0.,
        AnalyticShape::RingPrism { .. } => d[2] > 0. && 0. < r[0] && r[0] < r[1],
    };
    need(ok, "invalid analytic prism dimensions")?;
    Ok((o, d, r))
}
pub(crate) fn authored_commands(b: &AnalyticBody) -> Result<Vec<Value>> {
    need(id_ok(&b.id), "invalid analytic body ID")?;
    if crate::component_layout_analytic::rounded_band(b.shape) {
        return Ok(vec![corner_band::command(b)?]);
    }

    if let AnalyticShape::RectangularLoft {
        origin_mm,
        bottom_size_mm,
        top_offset_mm,
        top_size_mm,
        height_mm,
    } = b.shape
    {
        return loft_commands(
            &b.id,
            origin_mm,
            bottom_size_mm,
            top_offset_mm,
            top_size_mm,
            height_mm,
        );
    }
    if let AnalyticShape::ProfilePrism {
        origin_mm,
        axis,
        outline_mm,
        depth_mm,
    } = b.shape
    {
        return profile_commands(&b.id, origin_mm, axis, outline_mm, depth_mm);
    }
    if let AnalyticShape::SimpleProfilePrism {
        origin_mm,
        axis,
        outline_mm,
        depth_mm,
    } = b.shape
    {
        return simple_profile_commands(&b.id, origin_mm, axis, outline_mm, depth_mm);
    }
    if let AnalyticShape::ProfileToPlanePrism {
        origin_mm,
        axis,
        direction,
        profile,
        target_plane_mm,
    } = b.shape
    {
        return crate::profile_to_plane::commands(
            &b.id,
            origin_mm,
            axis,
            direction,
            profile,
            target_plane_mm,
        );
    }
    if let AnalyticShape::SlopedColumnPrism {
        origin_mm,
        outline_mm,
        top_plane_mm,
        construction_mode,
    } = b.shape
    {
        return crate::sloped_column::commands(
            &b.id,
            origin_mm,
            outline_mm,
            top_plane_mm,
            construction_mode,
        );
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening,
        top_plane_mm,
    } = b.shape
    {
        if let Some(p) = top_plane_mm {
            return crate::pitched_plate::commands(&b.id, origin_mm, profile, p, depth_mm);
        }
        if let Some(o) = side_opening {
            crate::wall_side_opening::validate(axis, profile, depth_mm, o)?;
            return Ok(vec![
                json!({"type":"extrude_orthogonal_prism_mm","id":b.id,"origin_mm":origin_mm,"outline_mm":profile.ring(0),"height_mm":depth_mm}),
            ]);
        }
        return plate_commands(&b.id, origin_mm, axis, profile, depth_mm);
    }
    let (o, d, [r, rr]) = dimensions(b.shape)?;
    let id = &b.id;
    let arc =
        |rad| json!([{"kind":"arc","center":[0,0],"radius":rad,"start_angle":0,"sweep_angle":TAU}]);
    let mut out = vec![match b.shape {
        AnalyticShape::RoundedCornerBandLoft { .. }
        | AnalyticShape::ProfilePrism { .. }
        | AnalyticShape::SimpleProfilePrism { .. }
        | AnalyticShape::ProfileToPlanePrism { .. }
        | AnalyticShape::SlopedColumnPrism { .. }
        | AnalyticShape::PlanarPlatePrism { .. }
        | AnalyticShape::RectangularLoft { .. } => {
            unreachable!()
        }
        AnalyticShape::RectPrism { .. } => {
            json!({"type":"box","id":id,"placement":frame(o),"width":d[0],"depth":d[1],"height":d[2]})
        }
        AnalyticShape::DiskPrism { .. } => {
            json!({"type":"cylinder","id":id,"placement":frame(o),"radius":rr,"height":d[2]})
        }
        AnalyticShape::RingPrism { .. } => {
            json!({"type":"extrude_profile_options","id":id,"profile":{
   "frame":frame(O),"outer":arc(rr),"holes":[arc(r)]},"direction":vec(Z),"distance":d[2],"both_sides":false})
        }
    }];
    if matches!(b.shape, AnalyticShape::RingPrism { .. }) && o != O {
        out.push(json!({"type":"move","body":id,"world_displacement":vec(o)}));
    }
    Ok(out)
}

use crate::planar_region::PlanarRegion;
use crate::profile_prism::{self, Outline};
use crate::simple_profile::{self, SimpleOutline};
const NOMINAL_ENDPOINT_TOLERANCE_M: f64 = 1e-8;
fn nominal_scalar(mm: i64) -> Result<f64> {
    need(
        mm.unsigned_abs() <= 1_000_000_000,
        "nominal mm outside layout domain",
    )?;
    Ok(mm as f64 / 1000.)
}
fn nominal_m3(mm: [i64; 3]) -> Result<V3> {
    Ok([
        nominal_scalar(mm[0])?,
        nominal_scalar(mm[1])?,
        nominal_scalar(mm[2])?,
    ])
}
fn simple_profile_commands(
    id: &str,
    origin: [i64; 3],
    axis: usize,
    outline: SimpleOutline,
    depth: i64,
) -> Result<Vec<Value>> {
    outline.triangles()?;
    let [u, v, n] = profile_prism::axes(axis)?;
    let unit = |a| std::array::from_fn(|i| if i == a { 1. } else { 0. });
    let o = nominal_m3(origin)?;
    let points = outline
        .slice()
        .iter()
        .map(|q| Ok([nominal_scalar(q[0])?, nominal_scalar(q[1])?]))
        .collect::<Result<Vec<_>>>()?;
    let d = nominal_scalar(depth)?;
    need(d > 0., "positive simple profile depth")?;
    let ring = (0..points.len())
        .map(|i| json!({"kind":"line","start":points[i],"end":points[(i+1)%points.len()]}))
        .collect::<Vec<_>>();
    let mut out = vec![
        json!({"type":"extrude_profile_options","id":id,"profile":{"frame":{"origin":vec(O),"x_axis":vec(unit(u)),"y_axis":vec(unit(v)),"normal":vec(unit(n))},"outer":ring,"holes":[]},"direction":vec(unit(n)),"distance":d,"both_sides":false}),
    ];
    if o != O {
        out.push(json!({"type":"move","body":id,"world_displacement":vec(o)}));
    }
    Ok(out)
}
/// Use the existing native planar profile extrusion once. The hole rings are
/// not separate solids, cutter approximations, or tessellated display faces.
fn plate_commands(
    id: &str,
    origin: [i64; 3],
    axis: usize,
    profile: PlanarRegion,
    depth: i64,
) -> Result<Vec<Value>> {
    let [u, v, n] = profile_prism::axes(axis)?;
    let unit = |a| std::array::from_fn(|i| if i == a { 1. } else { 0. });
    let o = nominal_m3(origin)?;
    let d = nominal_scalar(depth)?;
    need(d > 0., "positive plate thickness")?;
    let ring = |r: &[[i64; 2]]| -> Result<Vec<Value>> {
        let p = r
            .iter()
            .map(|q| Ok([nominal_scalar(q[0])?, nominal_scalar(q[1])?]))
            .collect::<Result<Vec<_>>>()?;
        Ok((0..p.len())
            .map(|i| json!({"kind":"line","start":p[i],"end":p[(i+1)%p.len()]}))
            .collect())
    };
    let outer = ring(profile.ring(0))?;
    let holes = (1..profile.ring_count())
        .map(|i| ring(profile.ring(i)))
        .collect::<Result<Vec<_>>>()?;
    let mut out = vec![
        json!({"type":"extrude_profile_options","id":id,"profile":{"frame":{"origin":vec(O),"x_axis":vec(unit(u)),"y_axis":vec(unit(v)),"normal":vec(unit(n))},"outer":outer,"holes":holes},"direction":vec(unit(n)),"distance":d,"both_sides":false}),
    ];
    if o != O {
        out.push(json!({"type":"move","body":id,"world_displacement":vec(o)}));
    }
    Ok(out)
}
fn certify_plate(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    axis: usize,
    profile: PlanarRegion,
    depth: i64,
) -> Result<Value> {
    plate_commands(&expected.id, origin, axis, profile, depth)?;
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], nominal_m3(origin)?, Y, Z)?,
        "native plate placement or identity",
    )?;
    let coords = simple_profile::vertices([0; 3], axis, profile.all_vertices(), depth)?
        .iter()
        .map(|p| nominal_m3(p.map(|x| x as i64)))
        .collect::<Result<Vec<_>>>()?;
    let counts = prove_section_rings(b, &coords, &profile.ring_lengths(), true)?;
    let residual = arr(&b["vertices"])?
        .iter()
        .map(|v| {
            let p = xy(&v["position"])?;
            Ok(coords
                .iter()
                .map(|q| (0..3).map(|i| (q[i] - p[i]).abs()).fold(0., f64::max))
                .fold(f64::INFINITY, f64::min))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .fold(0., f64::max);
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"loops":counts[3],"inner_rings_per_cap":profile.ring_count()-1,"volume_m3":{"numerator":(profile.twice_area()*depth as i128).to_string(),"denominator":"2000000000","times_pi":false},"volume_basis":"nominal_outer_minus_holes_integer_profile","material_proof":"actual_closed_planar_boundary_with_each_declared_hole_ring","native_vertex_max_residual_m":residual,"native_endpoint_tolerance_m":NOMINAL_ENDPOINT_TOLERANCE_M,"chart_endpoint_validation":"native_plane_numeric_chart"}),
    )
}
fn certify_pitched_plate(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    profile: PlanarRegion,
    p: crate::pitched_plate::TopPlane,
    depth: i64,
) -> Result<Value> {
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], nominal_m3(origin)?, Y, Z)?,
        "pitched native plate identity/placement",
    )?;
    let coords = crate::pitched_plate::points(profile, p, depth)?;
    let counts = prove_section_rings(b, &coords, &profile.ring_lengths(), true)?;
    let residual = arr(&b["vertices"])?
        .iter()
        .map(|v| {
            let point = xy(&v["position"])?;
            Ok(coords
                .iter()
                .map(|q| (0..3).map(|i| (q[i] - point[i]).abs()).fold(0., f64::max))
                .fold(f64::INFINITY, f64::min))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .fold(0., f64::max);
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"loops":counts[3],"inner_rings_per_cap":profile.ring_count()-1,"top_plane_local_source_mm":p,"vertical_thickness_mm":depth,"volume_m3":{"numerator":(profile.twice_area()*depth as i128).to_string(),"denominator":"2000000000","times_pi":false},"native_vertex_max_residual_m":residual,"native_endpoint_tolerance_m":NOMINAL_ENDPOINT_TOLERANCE_M,"material_proof":"actual_closed_native_planar_profile_vertical_extrusion_with_declared_holes"}),
    )
}
fn certify_side_opening(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    profile: PlanarRegion,
    h: i64,
    o: crate::wall_side_opening::SideOpening,
) -> Result<Value> {
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], nominal_m3(origin)?, Y, Z)?,
        "native side wall identity and placement",
    )?;
    let n = profile.ring(0).len();
    let counts = [2 * n + 8, 3 * n + 12, n + 6, n + 8, 6 * n + 24];
    let t = topo(b, counts)?;
    let to_coords = |ring: &str| -> Result<Vec<V3>> {
        arr(&lookup(&t.l, ring)?["coedges"])?
            .iter()
            .map(|id| {
                let co = lookup(&t.c, st(id)?)?;
                let e = lookup(&t.e, st(&co["edge"])?)?;
                need(
                    e["curve"]["kind"] == "line" && co["pcurve"]["kind"] == "line",
                    "side wall needs straight native rims",
                )?;
                xy(&lookup(&t.v, ends(e, co)?[0])?["position"])
            })
            .collect()
    };
    let matches = |a: &[V3], p: &[[i64; 3]]| -> bool {
        a.len() == p.len()
            && (0..a.len()).any(|i| {
                [false, true].into_iter().any(|rev| {
                    (0..a.len()).all(|k| {
                        let j = if rev {
                            (i + a.len() - k) % a.len()
                        } else {
                            (i + k) % a.len()
                        };
                        (0..3).all(|d| {
                            (a[k][d] - p[j][d] as f64 / 1000.).abs() <= NOMINAL_ENDPOINT_TOLERANCE_M
                        })
                    })
                })
            })
    };
    let mut wanted = crate::wall_side_opening::expected_rings(profile, h, o)?;
    let mut rims = vec![];
    for f in t.f.values() {
        need(
            f["surface"]["kind"] == "plane",
            "native side wall face not planar",
        )?;
        let outer = to_coords(st(&f["outer_loop"])?)?;
        let holes = arr(&f["inner_loops"])?;
        let ih = holes
            .iter()
            .map(|id| to_coords(st(id)?))
            .collect::<Result<Vec<_>>>()?;
        let idx = wanted
            .iter()
            .position(|(p, h)| {
                matches(&outer, p)
                    && h.len() == ih.len()
                    && h.iter().zip(&ih).all(|(p, a)| matches(a, p))
            })
            .ok_or_else(|| fail("native side wall differs from expected footprint/reveal rings"))?;
        wanted.remove(idx);
        if !holes.is_empty() {
            rims.push(json!({"face_id":f["id"],"loop_id":holes[0],"actual_vertices_m":ih[0]}));
        }
    }
    need(
        wanted.is_empty() && rims.len() == 2,
        "native side wall requires both complete rough aperture rims",
    )?;
    let sub = o.size_mm.iter().map(|&v| v as i128).product::<i128>();
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"loops":counts[3],"volume_m3":{"numerator":(profile.twice_area()*h as i128-2*sub).to_string(),"denominator":"2000000000","times_pi":false},"side_opening":{"local_rough_origin_mm":o.origin_mm,"local_rough_size_mm":o.size_mm,"through_axis":o.through_axis,"actual_outer_wall_rims":rims,"logical_fill_inferred":false},"material_proof":"actual_single_closed_wall_with_two_rims_and_four_reveal_faces"}),
    )
}
fn certify_simple_profile(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    axis: usize,
    outline: SimpleOutline,
    depth: i64,
) -> Result<Value> {
    simple_profile_commands(&expected.id, origin, axis, outline, depth)?;
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], nominal_m3(origin)?, Y, Z)?,
        "native simple profile placement or identity",
    )?;
    let coords = simple_profile::vertices([0; 3], axis, outline.slice(), depth)?
        .iter()
        .map(|p| nominal_m3(p.map(|x| x as i64)))
        .collect::<Result<Vec<_>>>()?;
    let counts = prove_section_topology(b, &coords, true)?;
    let residual = arr(&b["vertices"])?
        .iter()
        .map(|v| {
            let p = xy(&v["position"])?;
            Ok(coords
                .iter()
                .map(|q| (0..3).map(|i| (q[i] - p[i]).abs()).fold(0., f64::max))
                .fold(f64::INFINITY, f64::min))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .fold(0., f64::max);
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"volume_m3":{"numerator":(outline.twice_area()*depth as i128).to_string(),"denominator":"2000000000","times_pi":false},"volume_basis":"nominal_integer_profile","material_proof":"simple_integer_polygon_positive_volume_and_actual_closed_planar_boundary","native_vertex_max_residual_m":residual,"native_endpoint_tolerance_m":NOMINAL_ENDPOINT_TOLERANCE_M,"native_chart_domain_relative_epsilon_multiplier":8,"chart_endpoint_validation":"native_plane_numeric_chart"}),
    )
}

fn loft_commands(
    id: &str,
    origin: [i64; 3],
    bottom: [i64; 2],
    offset: [i64; 2],
    top: [i64; 2],
    height: i64,
) -> Result<Vec<Value>> {
    profile_prism::rectangular_loft(origin, bottom, offset, top, height)?;
    let o = m3(origin)?;
    let h = scalar(height)?;
    let [w, d] = [scalar(bottom[0])?, scalar(bottom[1])?];
    let [tw, td] = [scalar(top[0])?, scalar(top[1])?];
    let [ox, oy] = [scalar(offset[0])?, scalar(offset[1])?];
    let scale = [tw / w, td / d, 1.];
    // Scale factors are construction controls, not geometry receipts. Their
    // resulting vertices must equal the provided lattice endpoints exactly.
    // Check the local arithmetic before asking the native edit to proceed.
    need(
        w * scale[0] == tw && d * scale[1] == td,
        "native top scale cannot produce requested endpoint",
    )?;
    let mut commands =
        vec![json!({"type":"box","id":id,"placement":frame(O),"width":w,"depth":d,"height":h})];
    let target = json!({"kind":"face","body":id,"face":"f1"});
    if bottom != top {
        commands.push(json!({"type":"transform_subobject","target":target,"transform":{"kind":"scale","world_pivot":vec([0.,0.,h]),"factors":vec(scale)}}));
    }
    if offset != [0, 0] {
        commands.push(json!({"type":"transform_subobject","target":target,"transform":{"kind":"move","world_displacement":vec([ox,oy,0.])}}));
    }
    if o != O {
        commands.push(json!({"type":"move","body":id,"world_displacement":vec(o)}));
    }
    Ok(commands)
}
fn certify_loft(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    bottom: [i64; 2],
    offset: [i64; 2],
    top: [i64; 2],
    height: i64,
) -> Result<Value> {
    loft_commands(&expected.id, origin, bottom, offset, top, height)?;
    let coords = profile_prism::rectangular_loft([0; 3], bottom, offset, top, height)?
        .iter()
        .map(|p| m3(p.map(|c| c as i64)))
        .collect::<Result<Vec<_>>>()?;
    let [w, d] = bottom.map(i128::from);
    let [tw, td] = top.map(i128::from);
    let numerator = height as i128 * (2 * w * d + 2 * tw * td + w * td + tw * d);
    certify_planar_sections(
        bytes,
        b,
        expected,
        origin,
        &coords,
        numerator,
        "6000000000",
        "exact_integer_two_station_rectangular_loft_line_master_boundary",
    )
}

fn profile_commands(
    id: &str,
    origin: [i64; 3],
    axis: usize,
    outline: Outline,
    depth: i64,
) -> Result<Vec<Value>> {
    let [u, v, n] = profile_prism::axes(axis)?;
    let unit = |a| std::array::from_fn(|i| if i == a { 1. } else { 0. });
    let o = m3(origin)?;
    let points = outline
        .slice()
        .iter()
        .map(|q| Ok([scalar(q[0])?, scalar(q[1])?]))
        .collect::<Result<Vec<_>>>()?;
    let d = scalar(depth)?;
    need(d > 0., "positive profile depth")?;
    let ring = (0..points.len())
        .map(|i| json!({"kind":"line","start":points[i],"end":points[(i+1)%points.len()]}))
        .collect::<Vec<_>>();
    let mut result = vec![
        json!({"type":"extrude_profile_options","id":id,"profile":{"frame":{"origin":vec(O),"x_axis":vec(unit(u)),"y_axis":vec(unit(v)),"normal":vec(unit(n))},"outer":ring,"holes":[]},"direction":vec(unit(n)),"distance":d,"both_sides":false}),
    ];
    if o != O {
        result.push(json!({"type":"move","body":id,"world_displacement":vec(o)}));
    }
    Ok(result)
}

fn certify_profile(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    axis: usize,
    outline: Outline,
    depth: i64,
) -> Result<Value> {
    profile_commands(&expected.id, origin, axis, outline, depth)?;
    let coords = profile_prism::vertices([0; 3], axis, outline, depth)?
        .iter()
        .map(|p| m3(p.map(|c| c as i64)))
        .collect::<Result<Vec<_>>>()?;
    certify_planar_sections(
        bytes,
        b,
        expected,
        origin,
        &coords,
        outline.twice_area() * depth as i128,
        "2000000000",
        "exact_integer_convex_prism_line_master_boundary",
    )
}
fn certify_planar_sections(
    bytes: &[u8],
    b: &Value,
    expected: &AnalyticBody,
    origin: [i64; 3],
    coords: &[V3],
    numerator: i128,
    denominator: &str,
    method: &str,
) -> Result<Value> {
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], m3(origin)?, Y, Z)?,
        "native profile placement or identity",
    )?;
    let counts = prove_planar_section_topology(b, coords)?;
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"volume_m3":{"numerator":numerator.to_string(),"denominator":denominator,"times_pi":false},"material_proof":method,"chart_endpoint_validation":"native_plane_numeric_chart"}),
    )
}

/// Confirm true stored plane faces and line masters against the complete ordered
/// lower/upper endpoint rings; volume and placement claims remain caller-owned.
pub(crate) fn prove_planar_section_topology(b: &Value, coords: &[[f64; 3]]) -> Result<[usize; 5]> {
    prove_section_topology(b, coords, false)
}
fn prove_section_topology(b: &Value, coords: &[[f64; 3]], nominal: bool) -> Result<[usize; 5]> {
    prove_section_rings(b, coords, &[coords.len() / 2], nominal)
}
/// Identical endpoint/face/chart certificate with explicit cap loop ownership.
fn prove_section_rings(
    b: &Value,
    coords: &[[f64; 3]],
    ring_lengths: &[usize],
    nominal: bool,
) -> Result<[usize; 5]> {
    let same = |a: V3, b: V3| {
        if nominal {
            (0..3).all(|i| (a[i] - b[i]).abs() <= NOMINAL_ENDPOINT_TOLERANCE_M)
        } else {
            a == b
        }
    };
    let n = coords.len() / 2;
    need(
        n >= 3 && coords.len() == 2 * n,
        "invalid section ring count",
    )?;
    need(
        !ring_lengths.is_empty()
            && ring_lengths.iter().all(|k| *k >= 3)
            && ring_lengths.iter().sum::<usize>() == n,
        "section ring vertex coverage",
    )?;
    let mut ranges = Vec::new();
    let mut next = vec![0; n];
    let mut start = 0;
    for len in ring_lengths {
        let end = start + *len;
        ranges.push(start..end);
        for i in start..end {
            next[i] = if i + 1 == end { start } else { i + 1 };
        }
        start = end;
    }
    let counts = [2 * n, 3 * n, n + 2, n + 2 * ring_lengths.len(), 6 * n];
    let t = topo(b, counts)?;
    let mut indices = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (id, v) in &t.v {
        let p = xy(&v["position"])?;
        let ix = coords
            .iter()
            .position(|q| same(*q, p))
            .ok_or_else(|| fail("native polygon endpoint differs"))?;
        need(seen.insert(ix), "repeated profile vertex")?;
        indices.insert(*id, ix);
    }
    let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let mut wanted_edges = BTreeSet::new();
    let mut wanted_faces = BTreeSet::new();
    let canonical_face = |mut loops: Vec<Vec<usize>>| {
        for r in &mut loops {
            r.sort_unstable();
        }
        loops[1..].sort_unstable();
        loops
    };
    for offset in [0, n] {
        wanted_faces.insert(canonical_face(
            ranges
                .iter()
                .map(|r| r.clone().map(|i| i + offset).collect())
                .collect(),
        ));
    }
    for i in 0..n {
        let j = next[i];
        for e in [pair(i, j), pair(n + i, n + j), pair(i, n + i)] {
            wanted_edges.insert(e);
        }
        let mut face = vec![i, j, n + i, n + j];
        face.sort_unstable();
        wanted_faces.insert(vec![face]);
    }
    for e in t.e.values() {
        let a = indices[st(&e["start"])?];
        let z = indices[st(&e["end"])?];
        need(
            wanted_edges.remove(&pair(a, z))
                && e["curve"]["kind"] == "line"
                && range(&e["domain"], 0., 1.)
                && same(xy(&e["curve"]["start"])?, coords[a])
                && same(xy(&e["curve"]["end"])?, coords[z]),
            "native profile line master differs",
        )?;
    }
    need(wanted_edges.is_empty(), "profile edge coverage")?;
    let sub = |a: V3, b: V3| std::array::from_fn(|i| a[i] - b[i]);
    let dot = |a: V3, b: V3| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let cross = |a: V3, b: V3| {
        std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
    };
    let center = std::array::from_fn(|i| coords.iter().map(|p| p[i]).sum::<f64>() / (2 * n) as f64);
    for f in t.f.values() {
        let ls = loops_of(f)?;
        need(
            !ls.is_empty() && f["surface"]["kind"] == "plane",
            "profile face must have planar boundary loops",
        )?;
        let mut all_rings = Vec::new();
        let mut uv_lo = [f64::INFINITY; 2];
        let mut uv_hi = [f64::NEG_INFINITY; 2];
        let frame = &f["surface"]["frame"];
        let normal = xy(&frame["normal"])?;
        let o = xy(&frame["origin"])?;
        let u = xy(&frame["x_axis"])?;
        let v = xy(&frame["y_axis"])?;
        let sign = match f["orientation"].as_str() {
            Some("forward") => 1.,
            Some("reversed") => -1.,
            _ => return Err(fail("invalid profile face orientation")),
        };
        for lid in ls {
            let mut ring = Vec::new();
            for id in arr(&lookup(&t.l, lid)?["coedges"])? {
                let ce = lookup(&t.c, st(id)?)?;
                let ed = lookup(&t.e, st(&ce["edge"])?)?;
                let [a, z] = ends(ed, ce)?;
                ring.push(indices[a]);
                let pc = &ce["pcurve"];
                need(
                    pc["kind"] == "line" && range(&pc["domain"], 0., 1.),
                    "profile trim is not linear",
                )?;
                for (k, id) in [("start", a), ("end", z)] {
                    let uv = arr(&pc[k])?;
                    need(uv.len() == 2, "invalid plane UV")?;
                    let uu = num(&uv[0])?;
                    let vv = num(&uv[1])?;
                    for (k, x) in [uu, vv].into_iter().enumerate() {
                        uv_lo[k] = uv_lo[k].min(x);
                        uv_hi[k] = uv_hi[k].max(x);
                    }
                    let q = coords[indices[id]];
                    // Native unit plane charts can contain irrational normalisations.
                    // Only chart evaluation uses the native tolerance; the vertex/
                    // master and material-intersection witnesses above remain exact.
                    need(
                        (0..3).all(|i| (o[i] + u[i] * uu + v[i] * vv - q[i]).abs() <= 1e-8),
                        "native profile chart endpoint mismatch",
                    )?;
                }
            }
            need(ring.len() >= 3, "profile ring has fewer than three edges")?;
            all_rings.push(ring);
        }
        let ring = &all_rings[0];
        need(
            profile_chart_range(&f["domain"]["u"], uv_lo[0], uv_hi[0], nominal)
                && profile_chart_range(&f["domain"]["v"], uv_lo[1], uv_hi[1], nominal),
            "profile face bounds or loop mismatch",
        )?;
        if nominal {
            // A concave cap's first corner and average vertex centroid need not
            // classify its true outward side. Use the cyclic complete area
            // normal and each ordered original boundary edge instead.
            let area_normal = |ring: &[usize]| {
                let mut a = [0.; 3];
                for i in 0..ring.len() {
                    let c = cross(coords[ring[i]], coords[ring[(i + 1) % ring.len()]]);
                    for k in 0..3 {
                        a[k] += c[k];
                    }
                }
                a
            };
            let extrusion = sub(coords[n], coords[0]);
            let orientation = dot(
                area_normal(&(0..ring_lengths[0]).collect::<Vec<_>>()),
                extrusion,
            )
            .signum();
            need(orientation != 0., "simple profile orientation collapsed")?;
            let outward = if ring.iter().all(|i| *i < n) {
                extrusion.map(|q| -q)
            } else if ring.iter().all(|i| *i >= n) {
                extrusion
            } else {
                let bottom = ring.iter().copied().filter(|i| *i < n).collect::<Vec<_>>();
                need(
                    bottom.len() == 2,
                    "simple profile side must connect one boundary edge",
                )?;
                let (i, j) = if next[bottom[0]] == bottom[1] {
                    (bottom[0], bottom[1])
                } else {
                    need(
                        next[bottom[1]] == bottom[0],
                        "simple profile side adjacency",
                    )?;
                    (bottom[1], bottom[0])
                };
                cross(sub(coords[j], coords[i]), extrusion).map(|q| q * orientation)
            };
            need(
                dot(area_normal(&ring), normal) * sign > 0. && dot(outward, normal) * sign > 0.,
                "native simple profile inward or inconsistent face",
            )?;
            for h in &all_rings[1..] {
                need(
                    dot(area_normal(h), normal) * sign < 0.,
                    "native cap inner ring orientation",
                )?;
            }
        } else {
            let geometric = cross(
                sub(coords[ring[1]], coords[ring[0]]),
                sub(coords[ring[2]], coords[ring[1]]),
            );
            need(
                dot(geometric, normal) * sign > 0.
                    && dot(sub(center, coords[ring[0]]), normal) * sign < 0.,
                "native profile inward or inconsistent face",
            )?;
        }
        need(
            wanted_faces.remove(&canonical_face(all_rings)),
            "native face boundary differs from profile",
        )?;
    }
    need(wanted_faces.is_empty(), "profile face completeness")?;
    Ok(counts)
}

fn table<'a>(v: &'a Value, count: usize) -> Result<BTreeMap<&'a str, &'a Value>> {
    let mut m = BTreeMap::new();
    for e in arr(v)? {
        need(
            m.insert(st(&e["id"])?, e).is_none(),
            "duplicate topology ID",
        )?;
    }
    need(m.len() == count, "unexpected analytic topology cardinality")?;
    Ok(m)
}
type Refs<'a> = BTreeMap<&'a str, &'a Value>;
fn lookup<'a>(t: &Refs<'a>, id: &str) -> Result<&'a Value> {
    t.get(id)
        .copied()
        .ok_or_else(|| fail("dangling topology reference"))
}
struct Topo<'a> {
    v: Refs<'a>,
    e: Refs<'a>,
    f: Refs<'a>,
    l: Refs<'a>,
    c: Refs<'a>,
}
fn loops_of(f: &Value) -> Result<Vec<&str>> {
    let mut q = vec![st(&f["outer_loop"])?];
    for l in arr(&f["inner_loops"])? {
        q.push(st(l)?);
    }
    Ok(q)
}
fn ends<'a>(edge: &'a Value, co: &Value) -> Result<[&'a str; 2]> {
    let a = st(&edge["start"])?;
    let b = st(&edge["end"])?;
    match co["orientation"].as_str() {
        Some("forward") => Ok([a, b]),
        Some("reversed") => Ok([b, a]),
        _ => Err(fail("bad coedge direction")),
    }
}
fn topo(b: &Value, counts: [usize; 5]) -> Result<Topo<'_>> {
    let [v, e, f, l, c] = counts;
    let t = Topo {
        v: table(&b["vertices"], v)?,
        e: table(&b["edges"], e)?,
        f: table(&b["faces"], f)?,
        l: table(&b["loops"], l)?,
        c: table(&b["coedges"], c)?,
    };
    let shell = arr(&b["shells"])?;
    need(
        shell.len() == 1 && shell[0]["kind"] == "outer",
        "not one outer shell",
    )?;
    let ids = arr(&shell[0]["faces"])?
        .iter()
        .map(st)
        .collect::<Result<BTreeSet<_>>>()?;
    need(
        ids.len() == f
            && arr(&shell[0]["faces"])?.len() == f
            && ids.iter().copied().eq(t.f.keys().copied()),
        "shell face coverage",
    )?;
    let mut ls = BTreeSet::new();
    let mut cs = BTreeSet::new();
    let mut vs = BTreeSet::new();
    let mut es = BTreeMap::new();
    for f in t.f.values() {
        for id in loops_of(f)? {
            need(ls.insert(id), "multiply owned loop")?;
            let ring = arr(&lookup(&t.l, id)?["coedges"])?;
            need(!ring.is_empty(), "empty loop")?;
            let mut first = None;
            let mut previous = None;
            for x in ring {
                let id = st(x)?;
                need(cs.insert(id), "multiply owned coedge")?;
                let co = lookup(&t.c, id)?;
                let edge_id = st(&co["edge"])?;
                let ed = lookup(&t.e, edge_id)?;
                let twin_id = st(&co["twin"])?;
                let twin = lookup(&t.c, twin_id)?;
                need(
                    twin_id != id
                        && twin["twin"] == id
                        && twin["edge"] == edge_id
                        && twin["orientation"] != co["orientation"],
                    "invalid opposite twin",
                )?;
                need(
                    matches!(co["pcurve"]["kind"].as_str(), Some("line" | "arc")),
                    "nonanalytic pcurve",
                )?;
                let [a, b] = ends(ed, co)?;
                lookup(&t.v, a)?;
                lookup(&t.v, b)?;
                vs.insert(a);
                vs.insert(b);
                if let Some(p) = previous {
                    need(p == a, "broken loop chain")?;
                }
                first.get_or_insert(a);
                previous = Some(b);
                *es.entry(edge_id).or_insert(0) += 1;
            }
            need(first == previous, "not a closed loop")?;
        }
    }
    need(
        ls.len() == l
            && cs.len() == c
            && vs.len() == v
            && es.len() == e
            && es.values().all(|&n| n == 2),
        "incomplete topology ownership",
    )?;
    Ok(t)
}
fn masters<'a>(t: &Topo<'a>, lid: &str) -> Result<Vec<&'a Value>> {
    arr(&lookup(&t.l, lid)?["coedges"])?
        .iter()
        .map(|i| {
            let c = lookup(&t.c, st(i)?)?;
            lookup(&t.e, st(&c["edge"])?)
        })
        .collect()
}
fn cap(t: &Topo<'_>, face: &Value, z: f64, r: f64, rr: f64, h: f64) -> Result<()> {
    let s = &face["surface"];
    need(
        is_frame(&s["frame"], [0., 0., z], Y, Z)?
            && (z == 0. || z == h)
            && face["orientation"] == if z == 0. { "reversed" } else { "forward" },
        "cap frame/orientation",
    )?;
    let loops = loops_of(face)?;
    need(
        loops.len() == if r == 0. { 1 } else { 2 },
        "cap inner loop count",
    )?;
    for (i, l) in loops.iter().enumerate() {
        let radius = if i == 0 { rr } else { r };
        let edges = masters(t, l)?;
        need(
            range(&face["domain"]["u"], -rr, rr) && range(&face["domain"]["v"], -rr, rr),
            "cap support domain mismatch",
        )?;
        for (co_id, e) in arr(&lookup(&t.l, l)?["coedges"])?.iter().zip(&edges) {
            let co = lookup(&t.c, st(co_id)?)?;
            let pc = &co["pcurve"];
            let reversed = if i == 0 { z == 0. } else { z != 0. };
            let uv = arr(&pc["center"])?;
            let domain = &e["domain"];
            let master_span = [num(&domain["min"])?, num(&domain["max"])?];
            let [lo, hi] = if i == 0 {
                master_span
            } else {
                [-master_span[1], -master_span[0]]
            };
            need(
                pc["kind"] == "arc"
                    && num(&pc["radius"])? == radius
                    && uv.len() == 2
                    && num(&uv[0])? == 0.
                    && num(&uv[1])? == 0.
                    && pc["reversed"].as_bool() == Some(reversed)
                    && range(&pc["angles"], lo, hi)
                    && co["orientation"] == if z == 0. { "reversed" } else { "forward" },
                "cap pcurve is not the owned oriented circle trace",
            )?;
        }
        if r == 0. {
            need(edges.len() == 1, "cylinder rim coverage")?;
            let e = edges[0];
            let a = &e["curve"];
            need(
                a["kind"] == "circle"
                    && num(&a["radius"])? == radius
                    && is_frame(&a["frame"], [0., 0., z], Y, Z)?
                    && range(&e["domain"], 0., TAU)
                    && e["start"] == e["end"],
                "invalid circle rim",
            )?;
        } else {
            need(edges.len() == 2, "annulus rim coverage")?;
            let mut halves = [false; 2];
            let (y, n, spans) = if i == 0 {
                (Y, Z, [[0., PI], [PI, TAU]])
            } else {
                (NY, NZ, [[-TAU, -PI], [-PI, 0.]])
            };
            for e in edges {
                let a = &e["curve"];
                need(
                    a["kind"] == "arc"
                        && num(&a["radius"])? == radius
                        && is_frame(&a["frame"], [0., 0., z], y, n)?
                        && a["angles"] == e["domain"],
                    "invalid cap arc",
                )?;
                let j = spans
                    .iter()
                    .position(|x| range(&a["angles"], x[0], x[1]))
                    .ok_or_else(|| fail("noncanonical rim half"))?;
                need(!halves[j], "duplicate rim half")?;
                halves[j] = true;
            }
        }
    }
    Ok(())
}
fn prove_round(t: &Topo<'_>, h: f64, r: f64, rr: f64) -> Result<()> {
    let mut caps = [false; 2];
    let mut strips = BTreeSet::new();
    for f in t.f.values() {
        let s = &f["surface"];
        match s["kind"].as_str() {
            Some("plane") => {
                let z = xy(&s["frame"]["origin"])?[2];
                let i = usize::from(z != 0.);
                need(!caps[i], "duplicate horizontal cap")?;
                caps[i] = true;
                cap(t, f, z, r, rr, h)?;
            }
            Some("cylinder") if r == 0. => {
                need(
                    is_frame(&s["frame"], O, Y, Z)?
                        && num(&s["radius"])? == rr
                        && f["orientation"] == "forward"
                        && range(&f["domain"]["u"], 0., TAU)
                        && range(&f["domain"]["v"], 0., h),
                    "invalid cylinder support",
                )?;
                let ls = loops_of(f)?;
                need(ls.len() == 1, "cylinder side loop")?;
                let edges = masters(t, ls[0])?;
                need(
                    edges.len() == 4
                        && edges
                            .iter()
                            .filter(|e| e["curve"]["kind"] == "circle")
                            .count()
                            == 2
                        && edges
                            .iter()
                            .filter(|e| e["curve"]["kind"] == "line")
                            .count()
                            == 2,
                    "cylinder seam/rim ownership",
                )?;
                need(strips.insert((0, 0)), "duplicate cylinder support")?;
            }
            Some("extruded_surface") if r > 0. => {
                let a = &s["profile"];
                let rad = num(&a["radius"])?;
                let inner = rad == r;
                need(
                    (inner || rad == rr)
                        && a["kind"] == "arc"
                        && f["orientation"] == "forward"
                        && xy(&s["displacement"])? == [0., 0., h]
                        && range(&f["domain"]["v"], 0., 1.)
                        && a["angles"] == f["domain"]["u"],
                    "not an axial circular band",
                )?;
                let (y, n, angles) = if inner {
                    (NY, NZ, [[-TAU, -PI], [-PI, 0.]])
                } else {
                    (Y, Z, [[0., PI], [PI, TAU]])
                };
                need(is_frame(&a["frame"], O, y, n)?, "band radial orientation")?;
                let half = angles
                    .iter()
                    .position(|x| range(&a["angles"], x[0], x[1]))
                    .ok_or_else(|| fail("noncanonical band half"))?;
                let ls = loops_of(f)?;
                need(ls.len() == 1, "band side loop")?;
                let edges = masters(t, ls[0])?;
                need(
                    edges.len() == 4
                        && edges
                            .iter()
                            .filter(|e| e["curve"]["kind"] == "line")
                            .count()
                            == 2
                        && edges
                            .iter()
                            .filter(|e| {
                                e["curve"]["kind"] == "arc"
                                    && e["curve"]["radius"].as_f64() == Some(rad)
                            })
                            .count()
                            == 2,
                    "band rail/rim coverage",
                )?;
                need(
                    strips.insert((usize::from(inner), half)),
                    "duplicate band support",
                )?;
            }
            _ => return Err(fail("unexpected analytic support")),
        }
    }
    need(
        caps == [true, true] && strips.len() == if r == 0. { 1 } else { 4 },
        "incomplete round solid",
    )
}
fn prove_rect(t: &Topo<'_>, d: V3) -> Result<()> {
    let mut corners = BTreeSet::new();
    for v in t.v.values() {
        let p = xy(&v["position"])?;
        let mut i = 0;
        for n in 0..3 {
            if p[n] == d[n] {
                i |= 1 << n;
            } else {
                need(p[n] == 0., "box corner")?;
            }
        }
        need(corners.insert(i), "repeated box corner")?;
    }
    let mut sides = BTreeSet::new();
    for f in t.f.values() {
        let s = &f["surface"];
        let n = xy(&s["frame"]["normal"])?;
        let o = xy(&s["frame"]["origin"])?;
        let axis = (0..3)
            .find(|&k| n[k].abs() == 1.)
            .ok_or_else(|| fail("box support axis"))?;
        let hi = n[axis] > 0.;
        need(
            s["kind"] == "plane"
                && f["orientation"] == "forward"
                && n.iter().enumerate().all(|(i, &x)| i == axis || x == 0.)
                && o[axis] == if hi { d[axis] } else { 0. },
            "box plane/orientation",
        )?;
        let ls = loops_of(f)?;
        need(ls.len() == 1, "box face loop")?;
        let edges = masters(t, ls[0])?;
        need(edges.len() == 4, "box face edge count")?;
        for e in edges {
            need(e["curve"]["kind"] == "line", "box straight edge required")?;
            let points = [
                xy(&lookup(&t.v, st(&e["start"])?)?["position"])?,
                xy(&lookup(&t.v, st(&e["end"])?)?["position"])?,
            ];
            need(
                points.iter().all(|p| p[axis] == o[axis])
                    && points[0]
                        .iter()
                        .zip(points[1])
                        .filter(|(a, b)| **a != *b)
                        .count()
                        == 1
                    && xy(&e["curve"]["start"])? == points[0]
                    && xy(&e["curve"]["end"])? == points[1],
                "box support edge",
            )?;
        }
        need(sides.insert((axis, hi)), "duplicate box support")?;
    }
    need(sides.len() == 6, "incomplete box supports")
}

/// Prove native body-local surfaces, cap domains and topology against one
/// authorised shape. Supports only archives made by this bounded compiler.
pub fn certify_analytic_body(bytes: &[u8], expected: &AnalyticBody) -> Result<Value> {
    let b = strict_json_bounded_depth(bytes, 1024 * 1024, 24)
        .map_err(|_| fail("invalid native BRep archive"))?;
    if crate::component_layout_analytic::rounded_band(expected.shape) {
        return corner_band::certify(bytes, &b, expected);
    }
    if let AnalyticShape::RectangularLoft {
        origin_mm,
        bottom_size_mm,
        top_offset_mm,
        top_size_mm,
        height_mm,
    } = expected.shape
    {
        return certify_loft(
            bytes,
            &b,
            expected,
            origin_mm,
            bottom_size_mm,
            top_offset_mm,
            top_size_mm,
            height_mm,
        );
    }
    if let AnalyticShape::ProfilePrism {
        origin_mm,
        axis,
        outline_mm,
        depth_mm,
    } = expected.shape
    {
        return certify_profile(bytes, &b, expected, origin_mm, axis, outline_mm, depth_mm);
    }
    if let AnalyticShape::SimpleProfilePrism {
        origin_mm,
        axis,
        outline_mm,
        depth_mm,
    } = expected.shape
    {
        return certify_simple_profile(bytes, &b, expected, origin_mm, axis, outline_mm, depth_mm);
    }

    if let AnalyticShape::ProfileToPlanePrism {
        origin_mm,
        axis,
        direction,
        profile,
        target_plane_mm,
    } = expected.shape
    {
        need(
            b["schema"] == "tomo.brep/2"
                && b["id"] == expected.id
                && is_frame(&b["placement"], nominal_m3(origin_mm)?, Y, Z)?,
            "native profile-to-plane placement or identity",
        )?;
        let coords = crate::profile_to_plane::points(axis, direction, profile, target_plane_mm)?;
        let counts = prove_section_rings(&b, &coords, &profile.ring_lengths(), true)?;
        let residual = arr(&b["vertices"])?
            .iter()
            .map(|v| {
                let p = xy(&v["position"])?;
                Ok(coords
                    .iter()
                    .map(|q| (0..3).map(|i| (q[i] - p[i]).abs()).fold(0., f64::max))
                    .fold(f64::INFINITY, f64::min))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .fold(0., f64::max);
        let (n, d) = crate::profile_to_plane::volume(axis, direction, profile, target_plane_mm)?;
        return Ok(
            json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"loops":counts[3],"inner_rings_per_cap":profile.ring_count()-1,"volume_m3":{"numerator":n.to_string(),"denominator":d.to_string(),"times_pi":false},"volume_basis":"exact_nominal_affine_height_integral_over_outer_minus_holes","native_vertex_max_residual_m":residual,"native_endpoint_tolerance_m":NOMINAL_ENDPOINT_TOLERANCE_M,"material_proof":"actual_closed_native_profile_swept_to_source_plane"}),
        );
    }
    if let AnalyticShape::SlopedColumnPrism {
        origin_mm,
        outline_mm,
        top_plane_mm,
        construction_mode,
    } = expected.shape
    {
        need(
            b["schema"] == "tomo.brep/2"
                && b["id"] == expected.id
                && is_frame(&b["placement"], nominal_m3(origin_mm)?, Y, Z)?,
            "sloped column identity/placement",
        )?;
        let coords = crate::sloped_column::points(outline_mm, top_plane_mm)?;
        let counts = prove_section_rings(&b, &coords, &[outline_mm.slice().len()], true)?;
        let residual = arr(&b["vertices"])?
            .iter()
            .map(|v| {
                let p = xy(&v["position"])?;
                Ok(coords
                    .iter()
                    .map(|q| (0..3).map(|i| (q[i] - p[i]).abs()).fold(0., f64::max))
                    .fold(f64::INFINITY, f64::min))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .fold(0., f64::max);
        let (n, d) = crate::sloped_column::volume(outline_mm, top_plane_mm)?;
        return Ok(
            json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),"vertices":counts[0],"edges":counts[1],"faces":counts[2],"loops":counts[3],"volume_m3":{"numerator":n.to_string(),"denominator":d.to_string(),"times_pi":false},"volume_basis":"exact_nominal_affine_height_integral","native_vertex_max_residual_m":residual,"native_endpoint_tolerance_m":NOMINAL_ENDPOINT_TOLERANCE_M,"construction_mode":construction_mode,"material_proof":"actual_closed_native_flat_bottom_sloped_top_convex_column"}),
        );
    }
    if let AnalyticShape::PlanarPlatePrism {
        origin_mm,
        axis,
        profile,
        depth_mm,
        side_opening,
        top_plane_mm,
    } = expected.shape
    {
        if let Some(p) = top_plane_mm {
            return certify_pitched_plate(bytes, &b, expected, origin_mm, profile, p, depth_mm);
        }
        if let Some(o) = side_opening {
            return certify_side_opening(bytes, &b, expected, origin_mm, profile, depth_mm, o);
        }
        return certify_plate(bytes, &b, expected, origin_mm, axis, profile, depth_mm);
    }
    let (o, d, [r, rr]) = dimensions(expected.shape)?;
    need(
        b["schema"] == "tomo.brep/2"
            && b["id"] == expected.id
            && is_frame(&b["placement"], o, Y, Z)?,
        "native BRep identity/placement differs",
    )?;
    let counts = match expected.shape {
        AnalyticShape::RoundedCornerBandLoft { .. }
        | AnalyticShape::ProfilePrism { .. }
        | AnalyticShape::SimpleProfilePrism { .. }
        | AnalyticShape::ProfileToPlanePrism { .. }
        | AnalyticShape::SlopedColumnPrism { .. }
        | AnalyticShape::PlanarPlatePrism { .. }
        | AnalyticShape::RectangularLoft { .. } => {
            unreachable!()
        }
        AnalyticShape::RectPrism { .. } => [8, 12, 6, 6, 24],
        AnalyticShape::DiskPrism { .. } => [2, 3, 3, 3, 6],
        AnalyticShape::RingPrism { .. } => [8, 12, 6, 8, 24],
    };
    let t = topo(&b, counts)?;
    if rr == 0. {
        prove_rect(&t, d)?
    } else {
        prove_round(&t, d[2], r, rr)?;
    }
    // All solid measures are exact rational coefficients; π is symbolic.
    let (numerator, pi) = match expected.shape {
        AnalyticShape::RoundedCornerBandLoft { .. }
        | AnalyticShape::ProfilePrism { .. }
        | AnalyticShape::SimpleProfilePrism { .. }
        | AnalyticShape::ProfileToPlanePrism { .. }
        | AnalyticShape::SlopedColumnPrism { .. }
        | AnalyticShape::PlanarPlatePrism { .. }
        | AnalyticShape::RectangularLoft { .. } => {
            unreachable!()
        }
        AnalyticShape::RectPrism {
            size_mm: [a, b, h], ..
        } => (i128::from(a) * i128::from(b) * i128::from(h), false),
        AnalyticShape::DiskPrism {
            radius_mm,
            height_mm,
            ..
        } => (i128::from(radius_mm).pow(2) * i128::from(height_mm), true),
        AnalyticShape::RingPrism {
            inner_radius_mm,
            outer_radius_mm,
            height_mm,
            ..
        } => (
            (i128::from(outer_radius_mm).pow(2) - i128::from(inner_radius_mm).pow(2))
                * i128::from(height_mm),
            true,
        ),
    };
    Ok(
        json!({"id":expected.id,"shape":expected.shape,"archive_sha256":hash(bytes),
 "vertices":counts[0],"edges":counts[1],"faces":counts[2],
 "volume_m3":{"numerator":numerator.to_string(),"denominator":"1000000000","times_pi":pi}}),
    )
}

/// Certify the current bodies in a raw, independently reopened checkpoint.
/// Does not automatically admit document graph occurrences as root entities.
pub fn verify_analytic_checkpoint(bytes: &[u8], bodies: &[AnalyticBody]) -> Result<Vec<Value>> {
    let cp = strict_json_bounded_depth(bytes, CP_MAX, 32)
        .map_err(|_| fail("invalid native checkpoint"))?;
    need(
        matches!(
            cp["schema"].as_str(),
            Some(
                "tomo.session-history/1"
                    | "tomo.session-history/2"
                    | "tomo.session-history/3"
                    | "tomo.session-history/4"
            )
        ),
        "unknown native history schema",
    )?;
    let current = arr(&cp["current"])?;
    let snapshots = arr(&cp["snapshots"])?;
    need(
        current.len() == bodies.len() && !bodies.is_empty() && bodies.len() <= MAX_ANALYTIC_BODIES,
        "unexpected native root count",
    )?;
    let mut want = BTreeMap::new();
    for body in bodies {
        need(
            want.insert(body.id.as_str(), body).is_none(),
            "duplicate expected body",
        )?;
    }
    let mut result = Vec::new();
    for index in current {
        let row = index
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|i| snapshots.get(i))
            .ok_or_else(|| fail("invalid native snapshot index"))?;
        need(row["kind"] == "body", "nonbody in analytic checkpoint")?;
        let raw = st(&row["archive"])?;
        let b = strict_json_bounded_depth(raw.as_bytes(), 1024 * 1024, 24)
            .map_err(|_| fail("invalid native archive index"))?;
        let expected = want
            .remove(st(&b["id"])?)
            .ok_or_else(|| fail("unexpected or repeated native body"))?;
        result.push(certify_analytic_body(raw.as_bytes(), expected)?);
    }
    need(want.is_empty(), "missing expected analytic body")?;
    Ok(result)
}

/// Host preflight for the analytic document arm. Call before creating any
/// graph output; never round a staged occurrence onto the native grid.
pub fn preflight_analytic_occurrence_placement(plan: &Value) -> Result<()> {
    need(
        plan["schema"] == "tomoai.component-layout-analytic-plan/1",
        "expected typed analytic layout plan",
    )?;
    let simple_ids = arr(&plan["native_bodies"])?
        .iter()
        .filter(|b| {
            b["shape"]["kind"] == "simple_profile_prism"
                || b["shape"]["kind"] == "planar_plate_prism"
                || b["shape"]["kind"] == "sloped_column_prism"
                || b["shape"]["kind"] == "profile_to_plane_prism"
        })
        .filter_map(|b| b["id"].as_str())
        .collect::<BTreeSet<_>>();
    for p in arr(&plan["document_manifest_template"]["prototypes"])? {
        let nominal = arr(&p["members"])?
            .iter()
            .all(|id| id.as_str().is_some_and(|x| simple_ids.contains(x)));
        for i in arr(&p["instances"])? {
            let mm: [i64; 3] = serde_json::from_value(i["translation_mm"].clone())
                .map_err(|_| fail("invalid analytic occurrence placement"))?;
            if nominal {
                nominal_m3(mm)?;
            } else {
                m3(mm)?;
            }
        }
    }
    Ok(())
}

/// Preflight both staged definition commands and actual occurrence translations before any output.
/// Whole-body staging keeps create/transform commands for the same analytic
/// seed together, while respecting the actual native 1024-command batch cap.
fn analytic_command_batches(bodies: &[AnalyticBody]) -> Result<Vec<(usize, Vec<Value>)>> {
    if bodies.is_empty() || bodies.len() > MAX_ANALYTIC_BODIES {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            format!(
                "analytic definitions: requested {}, limit {MAX_ANALYTIC_BODIES}",
                bodies.len()
            ),
        ));
    }
    let mut ids = BTreeSet::new();
    let mut batches = Vec::new();
    let mut current = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        need(ids.insert(&body.id), "duplicate analytic body")?;
        let commands = authored_commands(body)
            .map_err(|e| Fault::new(e.code, format!("analytic seed {}: {}", body.id, e.message)))?;
        if commands.is_empty() || commands.len() > MAX_NATIVE_COMMANDS_PER_BATCH {
            return Err(Fault::new(
                ErrorCode::LimitExceeded,
                "single analytic body exceeds native stage capacity",
            ));
        }
        if current.len() + commands.len() > MAX_NATIVE_COMMANDS_PER_BATCH {
            batches.push((index, std::mem::take(&mut current)));
        }
        current.extend(commands);
    }
    if !current.is_empty() {
        batches.push((bodies.len(), current));
    }
    Ok(batches)
}
pub fn preflight_analytic_plan(plan: &Value) -> Result<()> {
    preflight_analytic_occurrence_placement(plan)?;
    let bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone())
        .map_err(|_| fail("invalid analytic body list"))?;
    analytic_command_batches(&bodies).map(|_| ())
}
pub(crate) fn analytic_capacity_summary(plan: &Value) -> Result<Value> {
    let bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone())
        .map_err(|_| fail("invalid analytic body list"))?;
    let batches = analytic_command_batches(&bodies)?;
    let occurrences = arr(&plan["world_components"])?.len();
    let voids = arr(&plan["world_protected_voids"])?.len();
    Ok(
        json!({"definition_bodies":{"used":bodies.len(),"limit":MAX_ANALYTIC_BODIES,"remaining":MAX_ANALYTIC_BODIES.saturating_sub(bodies.len())},"placed_occurrences":{"used":occurrences,"limit":MAX_ANALYTIC_OCCURRENCES,"remaining":MAX_ANALYTIC_OCCURRENCES.saturating_sub(occurrences)},"protected_voids":{"used":voids,"limit":MAX_ANALYTIC_VOIDS,"remaining":MAX_ANALYTIC_VOIDS.saturating_sub(voids)},"seed_commands":batches.iter().map(|(_,b)|b.len()).sum::<usize>(),"seed_stages":batches.iter().map(|(_,b)|b.len()).collect::<Vec<_>>(),"native_stage_command_limit":MAX_NATIVE_COMMANDS_PER_BATCH,"checkpoint_byte_limit":CP_MAX}),
    )
}
/// Cold-read readback for one isolated graph generated from the exact staged
/// analytic layout. Protected voids remain declared non-geometry constraints.
/// A returned report is not live-project authority or a quantity takeoff.
pub fn verify_analytic_occurrences(
    graph_cp: &[u8],
    stage_cp: &[u8],
    plan: &Value,
) -> Result<Value> {
    use crate::component_layout_analytic::{shapes_overlap, translate_shape};
    need(
        plan["schema"] == "tomoai.component-layout-analytic-plan/1"
            && plan["execution_authorized"] == false,
        "expected unexecuted analytic layout plan",
    )?;
    preflight_analytic_occurrence_placement(plan)?;
    let bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone())
        .map_err(|_| fail("bad analytic definition seed list"))?;
    let certificates = verify_analytic_checkpoint(stage_cp, &bodies)?;
    let mut manifest = plan["document_manifest_template"].clone();
    need(
        manifest["checkpoint_sha256"].is_null(),
        "prebound analytic document manifest",
    )?;
    manifest["checkpoint_sha256"] = json!(hash(stage_cp));
    let doc_plan = crate::reference_document_assembly::prepare(
        &serde_json::to_vec(&manifest).map_err(|_| fail("manifest cannot encode"))?,
        stage_cp,
    )?;
    let structural = crate::reference_document_assembly::verify(&doc_plan, stage_cp, graph_cp)?;
    let doc = strict_json_bounded_depth(graph_cp, CP_MAX, 32)
        .map_err(|_| fail("invalid cold analytic document"))?;
    let cursor = doc["cursor"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| fail("invalid analytic graph cursor"))?;
    let graph = arr(&doc["edits"])?
        .get(..cursor)
        .ok_or_else(|| fail("cursor outside analytic history"))?
        .iter()
        .rev()
        .find_map(|e| e.get("document"))
        .ok_or_else(|| fail("analytic document absent"))?;
    need(
        graph["schema"] == "tomo.document-graph/1"
            && graph["unit_system"] == 4
            && num(&graph["metres_per_unit"])? == 1.
            && arr(&doc["current"])?.is_empty(),
        "unexpected document units or loose roots",
    )?;
    let seeds: BTreeMap<_, _> = bodies.iter().map(|b| (b.id.as_str(), b)).collect();
    let proofs: BTreeMap<_, _> = certificates
        .iter()
        .map(|row| Ok((st(&row["id"])?, st(&row["archive_sha256"])?)))
        .collect::<Result<_>>()?;
    let objects = table(&graph["objects"], bodies.len())?;
    let defs = table(&graph["definitions"], arr(&manifest["prototypes"])?.len())?;
    let materials = table(&graph["materials"], arr(&manifest["materials"])?.len())?;
    let groups = table(&graph["groups"], arr(&manifest["groups"])?.len())?;
    let mut instance_groups = BTreeMap::new();
    for g in groups.values() {
        for member in arr(&g["members"])? {
            need(
                instance_groups
                    .insert(st(member)?, st(&g["name"])?)
                    .is_none(),
                "analytic occurrence belongs to multiple groups",
            )?;
        }
    }
    let mut want = BTreeMap::new();
    for row in arr(&plan["world_components"])? {
        need(
            want.len() < MAX_ANALYTIC_OCCURRENCES,
            "analytic occurrence witness limit",
        )?;
        let key = (st(&row["instance"])?, st(&row["definition_body"])?);
        need(
            want.insert(key, row).is_none(),
            "repeated analytic world witness",
        )?;
    }
    let mut world = Vec::<AnalyticShape>::new();
    let mut rows = Vec::new();
    let mut admitted_instances = BTreeSet::new();
    for instance in arr(&graph["instances"])? {
        let iid = st(&instance["id"])?;
        let iname = st(&instance["name"])?;
        need(
            admitted_instances.insert(iname)
                && instance["owner"]["kind"] == "model"
                && instance["mode"] == "normal",
            "duplicate or unsupported native occurrence",
        )?;
        let group = instance_groups
            .remove(iid)
            .ok_or_else(|| fail("ungrouped native occurrence"))?;
        let def = lookup(&defs, st(&instance["definition"])?)?;
        let nominal = arr(&def["members"])?.iter().all(|member| {
            member
                .as_str()
                .and_then(|id| objects.get(id))
                .and_then(|o| o["name"].as_str())
                .and_then(|id| seeds.get(id))
                .is_some_and(|b| {
                    matches!(
                        b.shape,
                        AnalyticShape::SimpleProfilePrism { .. }
                            | AnalyticShape::ProfileToPlanePrism { .. }
                            | AnalyticShape::SlopedColumnPrism { .. }
                            | AnalyticShape::PlanarPlatePrism { .. }
                    )
                })
        });
        let delta = exact_metre_translation(instance, nominal)?;
        for member in arr(&def["members"])? {
            let obj = lookup(&objects, st(member)?)?;
            let er = &obj["geometry"]["entity"];
            need(
                obj["geometry"]["kind"] == "definition_entity"
                    && er["kind"] == "body"
                    && obj["owner"]["kind"] == "definition"
                    && obj["owner"]["id"] == def["id"]
                    && obj["material_source"] == "object",
                "invalid definition object ownership/material",
            )?;
            let bid = st(&obj["name"])?;
            let seed = seeds
                .get(bid)
                .ok_or_else(|| fail("unexpected native definition body"))?;
            let raw = st(&er["archive"])?;
            need(
                proofs.get(bid).is_some_and(|&p| hash(raw.as_bytes()) == p),
                "actual definition geometry differs from certified staged archive",
            )?;
            let w = want
                .remove(&(iname, bid))
                .ok_or_else(|| fail("unexpected native placed body"))?;
            let shape = translate_shape(seed.shape, delta)?;
            let expected: AnalyticShape = serde_json::from_value(w["shape"].clone())
                .map_err(|_| fail("invalid world footprint witness"))?;
            need(
                shape == expected && w["group"] == group,
                "native world footprint or group differs from plan",
            )?;
            for &prior in &world {
                need(
                    !shapes_overlap(shape, prior)?,
                    "native world material overlap",
                )?;
            }
            let mat = lookup(&materials, st(&obj["material"])?)?;
            world.push(shape);
            let mut row = json!({"instance":iname,"definition_body":bid,"group":group,
                "material":st(&mat["name"])?,"translation_mm":delta,"shape":shape});
            if let AnalyticShape::PlanarPlatePrism {
                origin_mm,
                side_opening: Some(o),
                ..
            } = shape
            {
                let cert = certificates
                    .iter()
                    .find(|p| p["id"] == bid)
                    .ok_or_else(|| fail("side aperture source certificate"))?;
                row["native_wall_opening_relation"] = json!({"native_body_id":bid,"native_object_uuid":obj["id"],"native_definition_uuid":def["id"],"native_instance_uuid":instance["id"],"world_rough_opening_mm":{"origin_mm":std::array::from_fn::<_,3,_>(|k|origin_mm[k]+o.origin_mm[k]),"size_mm":o.size_mm},"actual_local_aperture":cert["side_opening"],"fill_inferred":false});
            }
            rows.push(row);
        }
    }
    need(
        want.is_empty() && instance_groups.is_empty() && !world.is_empty(),
        "incomplete analytic instance footprint coverage",
    )?;
    let voids = arr(&plan["world_protected_voids"])?;
    need(
        voids.len() <= MAX_ANALYTIC_VOIDS,
        "analytic protected void witness limit",
    )?;
    let mut void_ids = BTreeSet::new();
    for row in voids {
        let index = row["void_index"]
            .as_u64()
            .ok_or_else(|| fail("void witness ID absent"))?;
        let instance = match row.get("scope") {
            Some(v) if v == "world" => {
                need(
                    row.get("instance").is_none(),
                    "world clear volume must not carry an instance ID",
                )?;
                None
            }
            None => {
                let id = st(&row["instance"])?;
                need(
                    admitted_instances.contains(id),
                    "unknown declared clear volume instance",
                )?;
                Some(id)
            }
            _ => return Err(fail("unknown declared clear volume scope")),
        };
        need(
            void_ids.insert((instance, index)),
            "duplicate declared clear volume",
        )?;
        let shape: AnalyticShape = serde_json::from_value(row["shape"].clone())
            .map_err(|_| fail("invalid declared clear volume"))?;
        for &solid in &world {
            need(
                !shapes_overlap(solid, shape)?,
                "native occurrence intrudes protected void",
            )?;
        }
    }
    rows.sort_by(|a, b| {
        (a["instance"].as_str(), a["definition_body"].as_str())
            .cmp(&(b["instance"].as_str(), b["definition_body"].as_str()))
    });
    Ok(json!({
        "schema":"tomoai.analytic-native-occurrence-proof/1",
        "checkpoint_sha256":hash(graph_cp),"seed_checkpoint_sha256":hash(stage_cp),
        "native_graph":structural,"actual_world_components":rows,
        "verified_world_component_count":world.len(),"verified_clear_declared_void_count":voids.len(),
        "positive_material_overlap_count":0,"protected_void_intrusion_count":0,
        "footprint_method":if world.iter().copied().any(crate::component_layout_analytic::rounded_band)||voids.iter().any(|v|v["shape"]["kind"]=="rounded_corner_band_loft") {crate::component_layout_analytic::ROUNDED_FOOTPRINT_METHOD} else {"exact_integer_positive_volume"},
        "native_occurrence_takeoff_supported":false,
        "project_write_authorized":false,"survey_verified":false
    }))
}

/// Our graph contract uses only pure translation and compares both native
/// and metre lifts. Multiplication by eight exactly tests the 1/8 metre grid.
fn exact_metre_translation(instance: &Value, nominal: bool) -> Result<[i64; 3]> {
    let matrix = arr(&instance["metre_transform"])?;
    let native = arr(&instance["native_transform"])?;
    need(
        matrix.len() == 4 && native.len() == 4,
        "bad native occurrence transform",
    )?;
    let mut world = [0_i64; 3];
    for (i, (a, b)) in matrix.iter().zip(native).enumerate() {
        let a = arr(a)?;
        let b = arr(b)?;
        need(
            a.len() == 4 && b.len() == 4,
            "bad native occurrence matrix row",
        )?;
        for j in 0..4 {
            let x = num(&a[j])?;
            need(x == num(&b[j])?, "native and metre translation disagree")?;
            if i < 3 && j == 3 {
                if nominal {
                    let q = (x * 1000.).round();
                    need(
                        q.abs() <= 1_000_000_000. && nominal_scalar(q as i64)? == x,
                        "uncertified nominal millimetre occurrence translation",
                    )?;
                    world[i] = q as i64;
                } else {
                    let q = x * 8.;
                    need(
                        q.fract() == 0. && q.abs() <= 8_000_000.,
                        "uncertified metre occurrence grid",
                    )?;
                    world[i] = (q as i64) * 125;
                }
            } else {
                need(
                    x == if i == j { 1. } else { 0. },
                    "only native rigid translation admitted",
                )?;
            }
        }
    }
    Ok(world)
}

fn read_bounded(p: &Path, max: usize) -> Result<Vec<u8>> {
    let f = File::open(p).map_err(|_| unknown("native artifact unavailable"))?;
    let mut b = Vec::new();
    f.take((max + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| unknown("native artifact read failed"))?;
    if b.len() > max {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "native artifact exceeds budget",
        ));
    }
    Ok(b)
}
fn bin_sha(p: &Path) -> Result<String> {
    let mut f = File::open(p).map_err(|_| unknown("native binary unavailable"))?;
    let n = f
        .metadata()
        .map_err(|_| unknown("native metadata unavailable"))?
        .len();
    need(n > 0 && n <= 256 * 1024 * 1024, "native binary size")?;
    let mut h = Sha256::new();
    let mut sum = 0;
    let mut buf = [0; 64 * 1024];
    loop {
        let k = f
            .read(&mut buf)
            .map_err(|_| unknown("native binary read failed"))?;
        if k == 0 {
            break;
        }
        sum += k as u64;
        need(sum <= n, "native binary changed while hashing")?;
        h.update(&buf[..k]);
    }
    need(sum == n, "native binary changed while hashing")?;
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
fn fresh(p: &Path) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| unknown("could not create fresh native artifact"))
}
pub fn run_analytic_native(
    bodies: &[AnalyticBody],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    need(
        native.is_absolute()
            && out.is_absolute()
            && !out.exists()
            && pin.len() == 64
            && bin_sha(native)? == pin,
        "absolute pinned native binary and new output required",
    )?;
    let batches = analytic_command_batches(bodies)?;
    let mut stock_bodies = bodies.to_vec();
    let mut side_indices = Vec::new();
    for (i, b) in stock_bodies.iter_mut().enumerate() {
        if let AnalyticShape::PlanarPlatePrism { side_opening, .. } = &mut b.shape {
            if side_opening.take().is_some() {
                side_indices.push(i);
            }
        }
    }
    fs::create_dir(out).map_err(|_| unknown("fresh output directory required"))?;
    let mut previous = None;
    let mut previous_proofs = BTreeMap::<String, String>::new();
    let mut revision = 0u64;
    let mut stage_receipts = Vec::new();
    let mut actual = Vec::new();
    let mut final_sha = String::new();
    for (i, (end, commands)) in batches.iter().enumerate() {
        let last = i + 1 == batches.len() && side_indices.is_empty();
        let batch = out.join(if batches.len() == 1 {
            "analytic.batch.json".into()
        } else {
            format!("analytic-{i:03}.batch.json")
        });
        let checkpoint = out.join(if last {
            "master.checkpoint.json".into()
        } else {
            format!("stage-{i:03}.checkpoint.json")
        });
        let log = out.join(if batches.len() == 1 {
            "native-receipt.json".into()
        } else {
            format!("native-{i:03}.receipt.json")
        });
        let mut f = fresh(&batch)?;
        writeln!(f,"{}",json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":commands})).map_err(|_|unknown("native batch write failed"))?;
        f.sync_all()
            .map_err(|_| unknown("native batch sync failed"))?;
        drop(f);
        need(
            bin_sha(native)? == pin,
            "native carrier pin changed between analytic stages",
        )?;
        let mut command = Command::new(native);
        command.args(["kernel", "apply", "--commands"]).arg(&batch);
        if let Some(prior) = &previous {
            command.arg("--checkpoint-in").arg(prior);
        }
        let requires_plane = commands
            .iter()
            .any(|c| c["type"] == "extrude_profile_to_plane");
        let stderr_path = out.join(format!("native-{i:03}.stderr.txt"));
        let mut child = command
            .arg("--checkpoint-out")
            .arg(&checkpoint)
            .stdin(Stdio::null())
            .stdout(Stdio::from(fresh(&log)?))
            .stderr(if requires_plane {
                Stdio::from(fresh(&stderr_path)?)
            } else {
                Stdio::null()
            })
            .spawn()
            .map_err(|_| unknown("native subprocess unavailable"))?;
        let until =
            Instant::now() + Duration::from_secs(120 * ((commands.len() + 255) / 256) as u64);
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(unknown(
                        "native analytic stage result unavailable; no replay",
                    ));
                }
            }
        };
        if !status.success() && requires_plane {
            return Err(Fault::new(ErrorCode::Unsupported,
                format!("native profile-to-plane stage {i} refused; requires a compatible extrude_profile_to_plane carrier and valid native geometry; local receipt/stderr retained; no fallback executed")));
        }
        need(
            status.success(),
            &format!("native analytic stage {i} refused; local receipt retained"),
        )?;
        let report = strict_json_bounded_depth(&read_bounded(&log, 65536)?, 65536, 16)
            .map_err(|_| unknown("native apply receipt invalid"))?;
        let base = revision;
        revision += commands.len() as u64;
        need(
            report["ok"] == true
                && report["base_revision"] == base
                && report["revision"] == revision
                && report["body_count"] == *end as u64,
            "native apply receipt does not match expected staged effects",
        )?;
        let bytes = read_bounded(&checkpoint, CP_MAX)?;
        let cp = strict_json_bounded_depth(&bytes, CP_MAX, 32)
            .map_err(|_| unknown("cold native readback failed"))?;
        need(
            cp["revision"] == revision && cp["cursor"] == revision,
            "cold native history marker mismatch",
        )?;
        actual = verify_analytic_checkpoint(&bytes, &stock_bodies[..*end])?;
        let mut current = BTreeMap::new();
        for proof in &actual {
            current.insert(
                st(&proof["id"])?.to_owned(),
                st(&proof["archive_sha256"])?.to_owned(),
            );
        }
        need(
            previous_proofs
                .iter()
                .all(|(id, sha)| current.get(id) == Some(sha)),
            "previous analytic seed archives changed during staging",
        )?;
        final_sha = hash(&bytes);
        stage_receipts.push(json!({"stage":i,"base_revision":base,"revision":revision,"native_command_count":commands.len(),"body_count":end,"prior_archives_unchanged":previous_proofs.len(),"checkpoint_sha256":final_sha,"checkpoint_bytes":bytes.len(),"checkpoint_file":checkpoint.file_name().and_then(|s|s.to_str())}));
        previous_proofs = current;
        previous = Some(checkpoint);
    }
    // Native side cuts are bound only after reading actual canonical stock.
    // Each stage preserves all untargeted earlier archives and one root per wall.
    for (i, chunk) in side_indices
        .chunks(MAX_NATIVE_COMMANDS_PER_BATCH)
        .enumerate()
    {
        use std::ffi::OsStr;
        let prior = previous
            .as_ref()
            .ok_or_else(|| fail("native side wall stock missing"))?;
        let stock = read_bounded(prior, CP_MAX)?;
        let state = strict_json_bounded_depth(&stock, CP_MAX, 32)
            .map_err(|_| fail("native stock checkpoint"))?;
        let mut archives = BTreeMap::new();
        for index in arr(&state["current"])? {
            let row =
                &state["snapshots"][index.as_u64().ok_or_else(|| fail("stock index"))? as usize];
            let raw = st(&row["archive"])?;
            let b: Value = serde_json::from_str(raw).map_err(|_| fail("stock archive"))?;
            archives.insert(st(&b["id"])?.to_owned(), b);
        }
        let mut commands = Vec::new();
        let mut changed = BTreeSet::new();
        for &k in chunk {
            let b = &bodies[k];
            let AnalyticShape::PlanarPlatePrism {
                profile,
                depth_mm,
                side_opening: Some(o),
                ..
            } = b.shape
            else {
                return Err(fail("missing side aperture"));
            };
            commands.push(crate::wall_side_opening::bind(
                archives
                    .get(&b.id)
                    .ok_or_else(|| fail("missing actual side wall stock"))?,
                profile,
                depth_mm,
                o,
            )?);
            stock_bodies[k] = b.clone();
            changed.insert(b.id.clone());
        }
        let batch = out.join(format!("side-cut-{i:03}.batch.json"));
        let last = (i + 1) * MAX_NATIVE_COMMANDS_PER_BATCH >= side_indices.len();
        let cp = out.join(if last {
            "master.checkpoint.json".into()
        } else {
            format!("side-cut-{i:03}.checkpoint.json")
        });
        let mut f = fresh(&batch)?;
        writeln!(f,"{}",json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":commands})).map_err(|_|fail("write side cut batch"))?;
        f.sync_all().map_err(|_| fail("sync side cut batch"))?;
        drop(f);
        need(bin_sha(native)? == pin, "native carrier pin changed")?;
        let stdout = crate::agent_cad_binding::native_stdout_with_timeout(
            native,
            out,
            &[
                OsStr::new("kernel"),
                OsStr::new("apply"),
                OsStr::new("--commands"),
                batch.as_os_str(),
                OsStr::new("--checkpoint-in"),
                prior.as_os_str(),
                OsStr::new("--checkpoint-out"),
                cp.as_os_str(),
            ],
            65536,
            Duration::from_secs(120 * ((commands.len() + 255) / 256) as u64),
        )?;
        let mut log = fresh(&out.join(format!("side-cut-{i:03}.receipt.json")))?;
        log.write_all(&stdout)
            .map_err(|_| fail("side cut receipt"))?;
        let report = strict_json_bounded_depth(&stdout, 65536, 16)
            .map_err(|_| fail("native side cut receipt"))?;
        let base = revision;
        revision += commands.len() as u64;
        need(
            report["ok"] == true
                && report["base_revision"] == base
                && report["revision"] == revision
                && report["body_count"] == bodies.len(),
            "native side cut receipt mismatch",
        )?;
        let raw = read_bounded(&cp, CP_MAX)?;
        let state =
            strict_json_bounded_depth(&raw, CP_MAX, 32).map_err(|_| fail("side cut checkpoint"))?;
        need(
            state["revision"] == revision && state["cursor"] == revision,
            "side cut history drift",
        )?;
        actual = verify_analytic_checkpoint(&raw, &stock_bodies)?;
        let current = actual
            .iter()
            .map(|p| {
                Ok((
                    st(&p["id"])?.to_owned(),
                    st(&p["archive_sha256"])?.to_owned(),
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        need(
            previous_proofs
                .iter()
                .all(|(id, sha)| changed.contains(id) || current.get(id) == Some(sha)),
            "unselected native stock changed by side aperture",
        )?;
        final_sha = hash(&raw);
        stage_receipts.push(json!({"stage":batches.len()+i,"kind":"actual_side_opening","base_revision":base,"revision":revision,"native_command_count":commands.len(),"body_count":bodies.len(),"prior_archives_unchanged":bodies.len()-changed.len(),"checkpoint_sha256":final_sha,"checkpoint_bytes":raw.len(),"checkpoint_file":cp.file_name().and_then(|s|s.to_str()),"native_bound_commands":commands}));
        previous_proofs = current;
        previous = Some(cp);
    }
    Ok(
        json!({"schema":"tomoai.analytic-native-run/1","checkpoint":"master.checkpoint.json","checkpoint_sha256":final_sha,"native_revision":revision,"actual_solids":actual,"native_stage_receipts":stage_receipts,"actual_geometry_generated":true,"project_write_authorized":false,"verification_scope":"isolated_native_body_archives","model_calls":0}),
    )
}
#[cfg(test)]
#[path = "analytic_native_runner_tests.rs"]
mod tests;

#[path = "native_support_graph.rs"]
mod native_support_graph;
pub(crate) use native_support_graph::verify_native_support_with_diagnostic;

#[path = "portal_geometry_cold.rs"]
mod portal_geometry_cold;
pub(crate) use portal_geometry_cold::{
    verify_portal_geometry, verify_portal_geometry_with_applied_thickness,
};

#[path = "analytic_rounded_corner_band.rs"]
mod corner_band;
