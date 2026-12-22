//! Cold proof for the three independent rectilinear solids of a P20 portal.
//! No execution authority; caller binds the local P20 review and native bake.
use super::*;
const SCALE: i128 = 1_i128 << 62;
type T3 = [i128; 3];

fn ticks(raw: f64) -> Result<i128> {
    let scaled = raw * SCALE as f64;
    need(
        scaled.is_finite() && scaled.abs() <= (1_u128 << 82) as f64 && scaled.fract() == 0.,
        "portal factor outside exact dyadic range",
    )?;
    let i = scaled as i128;
    need(
        i as f64 / SCALE as f64 == raw,
        "portal factor not exactly reversible",
    )?;
    Ok(i)
}
fn q3(p: V3) -> Result<T3> {
    Ok([ticks(p[0])?, ticks(p[1])?, ticks(p[2])?])
}
fn metres(mm: i64) -> f64 {
    mm as f64 / 1000.
}
fn mm(v: &Value) -> Result<i64> {
    v.as_i64()
        .filter(|n| n.unsigned_abs() <= 1_000_000)
        .ok_or_else(|| fail("portal integer mm outside range"))
}
fn pair(v: &Value) -> Result<[i64; 2]> {
    let a = arr(v)?;
    need(a.len() == 2, "portal source pair arity")?;
    Ok([mm(&a[0])?, mm(&a[1])?])
}
fn segment(v: &Value) -> Result<[[i64; 2]; 2]> {
    let a = arr(v)?;
    need(a.len() == 2, "portal source segment arity")?;
    Ok([pair(&a[0])?, pair(&a[1])?])
}
fn uv(v: &Value) -> Result<[f64; 2]> {
    let a = arr(v)?;
    need(a.len() == 2, "portal pcurve arity")?;
    Ok([num(&a[0])?, num(&a[1])?])
}
fn unit(axis: usize) -> V3 {
    let mut v = O;
    v[axis] = 1.;
    v
}

struct BoxReadback {
    lo: T3,
    hi: T3,
    faces: [[String; 2]; 3],
}
fn lift(o: T3, axes: [(usize, i128); 3], local: T3) -> T3 {
    // All factors are bounded by 2^82; each output has only two terms.
    let mut world = o;
    for (k, (axis, sign)) in axes.into_iter().enumerate() {
        world[axis] += sign * local[k];
    }
    world
}

fn prove_body(
    raw: &str,
    id: &str,
    along: usize,
    stations: [i64; 2],
    center: i64,
    base: i64,
    height: i64,
    thickness: i64,
) -> Result<BoxReadback> {
    let b = strict_json_bounded_depth(raw.as_bytes(), 1024 * 1024, 24)
        .map_err(|_| fail("invalid cold portal BRep"))?;
    need(
        b["schema"] == "tomo.brep/2" && b["id"] == id,
        "portal body identity/schema",
    )?;
    let across = 1 - along;
    let side_sign = if along == 0 { 1i128 } else { -1i128 };
    let mut side = O;
    side[across] = side_sign as f64;
    let rail = unit(along);
    let a = metres(stations[0]);
    let z = metres(stations[1]);
    let delta = z - a;
    // Match pinned straight_solid_sweep arithmetic, not nominal length.
    let d = [metres(thickness), metres(height), (delta * delta).sqrt()];
    need(
        d.iter().all(|v| v.is_finite() && *v > 0.),
        "degenerate portal rectangle",
    )?;
    let mut corner = O;
    corner[along] = a;
    corner[across] = metres(center) - side_sign as f64 * (d[0] * 0.5);
    corner[2] = (metres(base) + d[1] * 0.5) - d[1] * 0.5;
    let p = &b["placement"];
    let origin = xy(&p["origin"])?;
    need(
        origin == corner
            && xy(&p["x_axis"])? == side
            && xy(&p["y_axis"])? == Z
            && xy(&p["normal"])? == rail,
        "portal raw placement differs from pinned cardinal bake formula",
    )?;
    let t = topo(&b, [8, 12, 6, 6, 24])?;
    prove_rect(&t, d)?;
    let axes = [(across, side_sign), (2, 1), (along, 1)];
    let mut faces: [[String; 2]; 3] = Default::default();
    for (fid, f) in &t.f {
        let fr = &f["surface"]["frame"];
        let n = xy(&fr["normal"])?;
        let axis = (0..3)
            .find(|&j| n[j].abs() == 1.)
            .ok_or_else(|| fail("portal face normal"))?;
        let hi = n[axis] > 0.;
        let x = xy(&fr["x_axis"])?;
        let y = xy(&fr["y_axis"])?;
        let u = (0..3)
            .find(|&j| x == unit(j))
            .ok_or_else(|| fail("portal face U"))?;
        let v = (0..3)
            .find(|&j| y == unit(j))
            .ok_or_else(|| fail("portal face V"))?;
        let cross = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let fo = xy(&fr["origin"])?;
        let mut want = O;
        want[axis] = if hi { d[axis] } else { 0. };
        need(
            u != v
                && cross == n
                && fo == want
                && range(&f["domain"]["u"], 0., d[u])
                && range(&f["domain"]["v"], 0., d[v]),
            "portal face chart not exact outward rectangle",
        )?;
        let ring = arr(&lookup(&t.l, st(&f["outer_loop"])?)?["coedges"])?;
        let corners = [[0., 0.], [d[u], 0.], [d[u], d[v]], [0., d[v]]];
        let mut seen = BTreeSet::new();
        for c in ring {
            let co = lookup(&t.c, st(c)?)?;
            let edge = lookup(&t.e, st(&co["edge"])?)?;
            let pc = &co["pcurve"];
            need(
                pc["kind"] == "line"
                    && range(&pc["domain"], 0., 1.)
                    && range(&edge["domain"], 0., 1.),
                "portal requires full linear trim and master",
            )?;
            let a = uv(&pc["start"])?;
            let b = uv(&pc["end"])?;
            let i = corners
                .iter()
                .position(|p| *p == a)
                .ok_or_else(|| fail("portal trim outside corners"))?;
            need(
                seen.insert(i) && b == corners[(i + 1) % 4],
                "portal trim repeats or reverses loop",
            )?;
            for (uv, vertex_id) in [a, b].into_iter().zip(ends(edge, co)?) {
                let mut at = fo;
                at[u] = uv[0];
                at[v] = uv[1];
                need(
                    xy(&lookup(&t.v, vertex_id)?["position"])? == at,
                    "portal pcurve differs from directed master endpoint",
                )?;
            }
        }
        need(seen.len() == 4, "portal chart loop incomplete")?;
        let (world_axis, sign) = axes[axis];
        let s = usize::from(if sign == 1 { hi } else { !hi });
        need(
            faces[world_axis][s].is_empty(),
            "duplicate signed supporting face",
        )?;
        faces[world_axis][s] = (*fid).to_owned();
    }
    let o = q3(origin)?;
    let p = lift(o, axes, q3(d)?);
    let lo = std::array::from_fn(|i| o[i].min(p[i]));
    let hi = std::array::from_fn(|i| o[i].max(p[i]));
    need(
        (0..3).all(|i| lo[i] < hi[i] && faces[i].iter().all(|s| !s.is_empty())),
        "portal missing supported material extent",
    )?;
    need(
        lo[along] == ticks(a)? && hi[along] == ticks(z)?,
        "portal raw rail has gap or intrusion at source station",
    )?;
    Ok(BoxReadback { lo, hi, faces })
}
fn interval(r: &BoxReadback, axis: usize) -> [i128; 2] {
    [r.lo[axis], r.hi[axis]]
}
fn tick_strings<const N: usize>(v: [i128; N]) -> [String; N] {
    v.map(|n| n.to_string())
}

/// Not an authorization API: use only same-run locally re-derived P20 plan.
pub(crate) fn verify_portal_geometry(checkpoint_bytes: &[u8], candidate: &Value) -> Result<Value> {
    verify_portal_geometry_inner(checkpoint_bytes, candidate, None)
}

pub(crate) fn verify_portal_geometry_with_applied_thickness(
    checkpoint_bytes: &[u8],
    original_candidate: &Value,
    applied_mm: i64,
) -> Result<Value> {
    verify_portal_geometry_inner(checkpoint_bytes, original_candidate, Some(applied_mm))
}

fn verify_portal_geometry_inner(
    checkpoint_bytes: &[u8],
    candidate: &Value,
    applied: Option<i64>,
) -> Result<Value> {
    need(
        candidate["schema"] == "tomoai.cad-wall-draft-plan/1"
            && candidate["state"] == "prepared_unexecuted_three_piece_blueprint"
            && candidate["expected_independent_closed_body_count"] == 3,
        "invalid portal recipe",
    )?;
    let w = &candidate["wall_band_witness"];
    let along = match w["along_axis"].as_str() {
        Some("x") => 0,
        Some("y") => 1,
        _ => return Err(fail("portal source axis not cardinal")),
    };
    let across = 1 - along;
    let bands = arr(&w["centerline_segments_mm"])?;
    need(bands.len() == 2, "portal needs two reviewed bands")?;
    let [a, b] = segment(&bands[0])?;
    let [c, d] = segment(&bands[1])?;
    let s = [a[along], b[along], c[along], d[along]];
    let center = a[across];
    let jambs = pair(&w["jamb_stations_mm"])?;
    let thickness = mm(&w["thickness_mm"])?;
    let [t0, t1] = pair(&w["support_offsets_mm"])?;
    need(
        s.windows(2).all(|p| p[0] < p[1])
            && [b, c, d].iter().all(|p| p[across] == center)
            && jambs == [s[1], s[2]]
            && mm(&w["gap_width_mm"])? == s[2] - s[1]
            && (20..=1000).contains(&thickness)
            && thickness % 2 == 0
            && [t0, t1] == [center - thickness / 2, center + thickness / 2]
            && candidate["source_original_thickness_mm"].as_i64() == Some(thickness),
        "portal source bands or jambs disagree",
    )?;
    let source_thickness = thickness;
    let source_offsets = [t0, t1];
    let thickness = match applied {
        None => source_thickness,
        Some(to) => {
            let controls = arr(&candidate["blueprint_plan"]["controls"])?;
            need(
                controls.len() == 1
                    && candidate["thickness_edit_control_key"] == "cad-thickness"
                    && controls[0]["key"] == "cad-thickness"
                    && controls[0]["value_mm"].as_i64() == Some(source_thickness),
                "portal applied thickness is not bound to the original control",
            )?;
            let min = mm(&controls[0]["min_mm"])?;
            let max = mm(&controls[0]["max_mm"])?;
            need(
                (20..=1000).contains(&min)
                    && (20..=1000).contains(&max)
                    && min < max
                    && (min..=max).contains(&source_thickness)
                    && (min..=max).contains(&to)
                    && to % 2 == 0,
                "portal applied thickness is outside the confirmed even-mm control range",
            )?;
            to
        }
    };
    let [t0, t1] = if applied.is_some() {
        [center - thickness / 2, center + thickness / 2]
    } else {
        source_offsets
    };
    let dims = &candidate["binding"]["vertical_inputs"];
    for name in ["base", "wall_height", "opening_head_above_base"] {
        need(
            matches!(
                dims[name]["basis"].as_str(),
                Some("user_confirmed_design" | "explicit_concept_assumption")
            ),
            "portal vertical value lacks explicit design basis",
        )?;
    }
    let base = mm(&dims["base"]["mm"])?;
    let height = mm(&dims["wall_height"]["mm"])?;
    let head = mm(&dims["opening_head_above_base"]["mm"])?;
    need(
        (200..=20_000).contains(&height) && (100..=height - 100).contains(&head),
        "portal invalid height/head",
    )?;
    let cp = strict_json_bounded_depth(checkpoint_bytes, CP_MAX, 32)
        .map_err(|_| fail("invalid cold portal checkpoint"))?;
    need(
        matches!(
            cp["schema"].as_str(),
            Some(
                "tomo.session-history/1"
                    | "tomo.session-history/2"
                    | "tomo.session-history/3"
                    | "tomo.session-history/4"
                    | "tomo.session-history/5"
                    | "tomo.session-history/6"
            )
        ) && cp["revision"].as_u64() == Some(1)
            && cp["cursor"].as_u64() == Some(1)
            && arr(&cp["edits"])?.len() == 1,
        "portal requires fresh one-edit isolated native checkpoint",
    )?;
    let current = arr(&cp["current"])?;
    let snaps = arr(&cp["snapshots"])?;
    need(
        current.len() == 3,
        "portal requires exactly three live native bodies",
    )?;
    let spec = [
        ("wall-side-first-level-00", [s[0], s[1]], base, height),
        ("wall-side-second-level-00", [s[2], s[3]], base, height),
        (
            "wall-above-opening-level-00",
            [s[1], s[2]],
            base + head,
            height - head,
        ),
    ];
    let mut rows = BTreeMap::new();
    let mut body_sha = BTreeMap::new();
    for idx in current {
        let i = idx
            .as_u64()
            .and_then(|x| usize::try_from(x).ok())
            .ok_or_else(|| fail("portal snapshot index"))?;
        let snap = snaps
            .get(i)
            .ok_or_else(|| fail("portal snapshot missing"))?;
        need(snap["kind"] == "body", "portal snapshot not a body")?;
        let raw = st(&snap["archive"])?;
        let b = strict_json_bounded_depth(raw.as_bytes(), 1024 * 1024, 24)
            .map_err(|_| fail("invalid portal body"))?;
        let id = st(&b["id"])?;
        let &(key, stations, z, h) = spec
            .iter()
            .find(|p| p.0 == id)
            .ok_or_else(|| fail("unbound portal body"))?;
        let read = prove_body(raw, key, along, stations, center, z, h, thickness)?;
        need(rows.insert(key, read).is_none(), "duplicate portal body")?;
        body_sha.insert(key, hash(raw.as_bytes()));
    }
    let l = rows
        .get(spec[0].0)
        .ok_or_else(|| fail("missing left portal body"))?;
    let r = rows
        .get(spec[1].0)
        .ok_or_else(|| fail("missing right portal body"))?;
    let h = rows
        .get(spec[2].0)
        .ok_or_else(|| fail("missing header portal body"))?;
    need(
        interval(l, across) == interval(r, across)
            && interval(l, across) == interval(h, across)
            && interval(l, 2) == interval(r, 2)
            && h.hi[2] == l.hi[2]
            && l.lo[2] < h.lo[2]
            && h.lo[2] < h.hi[2]
            && l.hi[along] == h.lo[along]
            && h.hi[along] == r.lo[along]
            && l.hi[along] < r.lo[along],
        "portal raw surfaces have step, gap, intrusion, or no through aperture",
    )?;
    let axes = ["x", "y", "z"];
    let contact = |lo: &BoxReadback, lo_id: &str, hi: &BoxReadback, hi_id: &str| {
        json!({
        "lower_station_body":lo_id,"lower_station_face":lo.faces[along][1],
        "higher_station_body":hi_id,"higher_station_face":hi.faces[along][0],
        "station_ticks":lo.hi[along].to_string(),
        "signed_gap_ticks":(hi.lo[along]-lo.hi[along]).to_string(),
        "clip_axes":[axes[across],"z"],
        "clip_ticks":[tick_strings(interval(h,across)),tick_strings(interval(h,2))],
        "positive_area":true})
    };
    let cross = interval(h, across);
    let nominal_error =
        |raw: i128, nominal: i64| (raw * 1000 - i128::from(nominal) * SCALE).to_string();
    let mut proof = json!({
        "schema":"tomoai.cad-portal-native-geometry/1","state":"cold_exact_three_piece_verified",
        "checkpoint_sha256":hash(checkpoint_bytes),"native_body_sha256":body_sha,
        "station_axis":axes[along],"ticks_per_metre":SCALE.to_string(),
        "nominal_jamb_stations_mm":jambs,"nominal_width_mm":s[2]-s[1],"nominal_thickness_mm":thickness,
        "vertical_design":dims,"source_basis":candidate["binding"],
        "raw_registered_station_ticks":tick_strings([l.lo[along],h.lo[along],h.hi[along],r.hi[along]]),
        "raw_jamb_ticks":tick_strings(interval(h,along)),"raw_thickness_ticks":tick_strings(cross),
        "raw_base_head_top_ticks":tick_strings([l.lo[2],h.lo[2],h.hi[2]]),
        "raw_minus_nominal_error_denominator":(SCALE*1000).to_string(),
        "raw_minus_nominal_error_numerators":{"thickness_supports":[nominal_error(cross[0],t0),nominal_error(cross[1],t1)],
          "base_head_top":[nominal_error(l.lo[2],base),nominal_error(h.lo[2],base+head),nominal_error(h.hi[2],base+height)]},
        "end_contacts":[contact(l,spec[0].0,h,spec[2].0),contact(h,spec[2].0,r,spec[1].0)],
        "independent_closed_body_count":3,"positive_volume_overlap":false,"open_through_aperture":true,
        "fused_body":false,"door_leaf_generated":false,"structural_safety_assessed":false,
        "associative_update_verified":false});
    if applied.is_some() {
        proof["schema"] = json!("tomoai.cad-portal-native-geometry/2");
        proof["source_original_thickness_mm"] = json!(source_thickness);
        proof["source_original_support_offsets_mm"] = json!(source_offsets);
        proof["applied_thickness_mm"] = json!(thickness);
        proof["applied_nominal_support_offsets_mm"] = json!([t0, t1]);
        proof["raw_minus_nominal_thickness_support_basis"] =
            json!("applied_nominal_design_offsets_not_original_cad_faces");
        proof["raw_midpoint_minus_canonical_source_center_twice_ticks"] =
            json!((cross[0] + cross[1] - 2 * ticks(metres(center))?).to_string());
    }
    Ok(proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nominal_equality_does_not_replace_raw_station_incidence() {
        let d = metres(2600) - metres(1700);
        assert_ne!(d, metres(900));
        assert_eq!(
            ticks(metres(1700)).unwrap() + ticks(d).unwrap(),
            ticks(metres(2600)).unwrap()
        );
        for (start, end, gap) in [(10, 210, 40), (10, 110, -24), (200, 440, 0)] {
            let a = metres(start);
            let z = metres(end);
            let d = ((z - a) * (z - a)).sqrt();
            assert_eq!(
                ticks(z).unwrap() - ticks(a).unwrap() - ticks(d).unwrap(),
                gap
            );
        }
        assert!(ticks(f64::NAN).is_err());
        assert!(ticks(f64::from_bits(1)).is_err());
    }
}

#[cfg(test)]
mod cold_fixture_tests {
    use super::*;
    // Actual locally generated source-derived archives are not distributed.
    // Supply an explicitly selected directory containing the two exact bytes.
    fn fixture() -> (Vec<u8>, Value) {
        let dir = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_PORTAL_LOCAL_FIXTURE")
                .expect("explicit local fixture directory required"),
        );
        let native = std::fs::read(dir.join("native.json")).unwrap();
        let candidate = std::fs::read(dir.join("candidate.json")).unwrap();
        assert_eq!(
            hash(&native),
            "032d09bd34f64eb4843469bb3b1d5b2b7fdca9529baddbd0e965dc3bd87a4fc8"
        );
        assert_eq!(
            hash(&candidate),
            "b66d039b1422328c21e6727e1acf9389135fcbf994e00587fa2e9ab4ebce5cbd"
        );
        (native, serde_json::from_slice(&candidate).unwrap())
    }
    #[test]
    #[ignore = "requires explicitly selected local native/source archive; not distributed"]
    fn real_cold_portal_zero_contacts_and_through_aperture() {
        let (native, candidate) = fixture();
        let p = verify_portal_geometry(&native, &candidate).unwrap();
        assert_eq!(p["state"], "cold_exact_three_piece_verified");
        assert_eq!(p["independent_closed_body_count"], 3);
        assert_eq!(p["open_through_aperture"], true);
        assert_eq!(p["positive_volume_overlap"], false);
        assert_eq!(p["nominal_width_mm"], 900);
        for x in p["end_contacts"].as_array().unwrap() {
            assert_eq!(x["signed_gap_ticks"], "0");
            assert_eq!(x["positive_area"], true);
        }
        assert_ne!(
            p["raw_minus_nominal_error_numerators"]["thickness_supports"][0],
            "0"
        );
    }
    #[test]
    #[ignore = "requires explicitly selected local native/source archive; not distributed"]
    fn actual_native_archive_tamper_raw_seam_trim_and_design_rejected() {
        let (native, c) = fixture();
        let cp: Value = serde_json::from_slice(&native).unwrap();
        for which in 0..3 {
            let mut bad = cp.clone();
            let idx = bad["current"][0].as_u64().unwrap() as usize;
            let mut body: Value =
                serde_json::from_str(bad["snapshots"][idx]["archive"].as_str().unwrap()).unwrap();
            match which {
                0 => {
                    let q = body["placement"]["origin"]["y"].as_f64().unwrap();
                    body["placement"]["origin"]["y"] = json!(f64::from_bits(q.to_bits() + 1));
                }
                1 => {
                    body["coedges"][0]["pcurve"]["end"][0] = json!(0.1);
                }
                _ => {
                    body["edges"][0]["domain"]["max"] = json!(0.5);
                }
            }
            bad["snapshots"][idx]["archive"] = json!(serde_json::to_string(&body).unwrap());
            assert!(verify_portal_geometry(&serde_json::to_vec(&bad).unwrap(), &c).is_err());
        }
        let mut wrong = c;
        wrong["binding"]["vertical_inputs"]["opening_head_above_base"]["mm"] = json!(2126);
        assert!(verify_portal_geometry(&native, &wrong).is_err());
    }
}
