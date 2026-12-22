//! Cold readback for explicit rectangular face-contact graphs; no load assessment.
use super::*;
use crate::architectural_dyadic::{MAX_MM, Q};

#[derive(Clone, Copy)]
struct Span<T> {
    lo: [T; 3],
    hi: [T; 3],
}
struct Body {
    nominal: Span<i64>,
    actual: Span<Q>,
    low_face: String,
    high_face: String,
    low_faces: [Option<String>; 3],
    high_faces: [Option<String>; 3],
    native_instance_id: String,
    native_object_id: String,
    native_definition_id: String,
}
fn parse_mm(v: &Value) -> Result<[i64; 3]> {
    let p: [i64; 3] =
        serde_json::from_value(v.clone()).map_err(|_| fail("expected named integer-mm triple"))?;
    need(
        p.iter().all(|x| x.unsigned_abs() <= MAX_MM as u64),
        "native support exceeds bounded exact mm input",
    )?;
    Ok(p)
}
fn point(p: [i64; 3], raw: V3) -> Result<[Q; 3]> {
    let mut q = [Q::ZERO; 3];
    for j in 0..3 {
        q[j] = Q::from_native_mm(p[j], raw[j])
            .ok_or_else(|| fail("noncanonical cold native support coordinate"))?;
    }
    Ok(q)
}
fn actual_body(
    raw: &str,
    id: &str,
    world: Span<i64>,
    size: [i64; 3],
    delta_mm: [i64; 3],
    delta: [Q; 3],
    native_instance_id: &str,
    native_object_id: &str,
    native_definition_id: &str,
) -> Result<Body> {
    let b = strict_json_bounded_depth(raw.as_bytes(), 1024 * 1024, 24)
        .map_err(|_| fail("invalid cold support archive"))?;
    let mut local_mm = [0; 3];
    for j in 0..3 {
        local_mm[j] = world.lo[j]
            .checked_sub(delta_mm[j])
            .ok_or_else(|| fail("support origin overflow"))?;
    }
    let o = local_mm.map(|v| v as f64 / 1000.);
    let d = size.map(|v| v as f64 / 1000.);
    need(
        b["schema"] == "tomo.brep/2" && b["id"] == id && is_frame(&b["placement"], o, Y, Z)?,
        "support body/frame mismatch",
    )?;
    let t = topo(&b, [8, 12, 6, 6, 24])?;
    prove_rect(&t, d)?;
    let mut low_face = None;
    let mut high_face = None;
    let mut low_faces: [Option<String>; 3] = Default::default();
    let mut high_faces: [Option<String>; 3] = Default::default();
    let mut bound = [0.; 3];
    for (fid, f) in t.f {
        let fr = &f["surface"]["frame"];
        let n = xy(&fr["normal"])?;
        if n == NZ {
            low_face = Some(fid.to_owned());
        }
        if n == Z {
            high_face = Some(fid.to_owned());
        }
        let v = xy(&fr["origin"])?;
        for j in 0..3 {
            if n[j] == 1. {
                bound[j] = v[j];
                high_faces[j] = Some(fid.to_owned());
            } else if n[j] == -1. {
                low_faces[j] = Some(fid.to_owned());
            }
        }
    }
    let origin = point(local_mm, xy(&b["placement"]["origin"])?)?;
    let length = point(size, bound)?;
    let mut lo = [Q::ZERO; 3];
    let mut hi = lo;
    for j in 0..3 {
        lo[j] = origin[j]
            .checked_add(delta[j])
            .ok_or_else(|| fail("native support translation overflow"))?;
        hi[j] = lo[j]
            .checked_add(length[j])
            .ok_or_else(|| fail("native support endpoint overflow"))?;
    }
    Ok(Body {
        nominal: world,
        actual: Span { lo, hi },
        low_face: low_face.ok_or_else(|| fail("missing BRep lower support face"))?,
        high_face: high_face.ok_or_else(|| fail("missing BRep upper support face"))?,
        low_faces,
        high_faces,
        native_instance_id: native_instance_id.to_owned(),
        native_object_id: native_object_id.to_owned(),
        native_definition_id: native_definition_id.to_owned(),
    })
}
fn check_matrix(i: &Value, mm: [i64; 3]) -> Result<[Q; 3]> {
    let m = arr(&i["metre_transform"])?;
    let n = arr(&i["native_transform"])?;
    need(
        m.len() == 4 && n.len() == 4,
        "invalid support instance matrix",
    )?;
    let mut raw = [0.; 3];
    for (row, (a, b)) in m.iter().zip(n).enumerate() {
        let a = arr(a)?;
        let b = arr(b)?;
        need(a.len() == 4 && b.len() == 4, "invalid support matrix row")?;
        for col in 0..4 {
            let x = num(&a[col])?;
            need(x == num(&b[col])?, "native/metre matrices differ")?;
            if row < 3 && col == 3 {
                raw[row] = x;
            } else {
                need(
                    x == f64::from(u8::from(row == col)),
                    "nontranslation support instance",
                )?;
            }
        }
    }
    point(mm, raw)
}
fn kind<T: Copy + Ord>(a: Span<T>, b: Span<T>) -> [std::cmp::Ordering; 3] {
    std::array::from_fn(|j| a.hi[j].min(b.hi[j]).cmp(&a.lo[j].max(b.lo[j])))
}
fn tick(q: Q) -> Result<i128> {
    q.error_numerator(0)
        .and_then(|v| v.checked_div(1000))
        .ok_or_else(|| fail("native support tick overflow"))
}
fn by_id<'a>(rows: &'a [Value], id: &Value) -> Result<&'a Value> {
    st(id)?;
    let mut it = rows.iter().filter(|r| r["id"] == *id);
    let row = it
        .next()
        .ok_or_else(|| fail("unknown support document row"))?;
    need(it.next().is_none(), "duplicate support document ID")?;
    Ok(row)
}
fn key(row: &Value) -> Result<(&str, &str)> {
    Ok((
        st(&row["selector"]["instance"])?,
        st(&row["definition_body"])?,
    ))
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum SupportIssue {
    DeclaredZGap,
    DeclaredZOverlap,
    DeclaredFootprintLost,
    DeclaredLateralGap,
    DeclaredLateralOverlap,
    DeclaredLateralFootprintLost,
    RawVolumeOverlap,
    RawUndeclaredFaceContact,
    RawBoundaryDimensionChanged,
    InvalidBindingOrUnsupported,
}

impl SupportIssue {
    fn action(self) -> &'static str {
        match self {
            Self::DeclaredZGap | Self::DeclaredZOverlap => {
                "check_authored_vertical_datums_and_prepare_a_new_isolated_candidate"
            }
            Self::DeclaredFootprintLost => {
                "check_footprint_overlap_do_not_treat_edge_or_point_as_support"
            }
            Self::DeclaredLateralGap | Self::DeclaredLateralOverlap => {
                "check_authored_lateral_datums_do_not_snap_or_remove_clearance"
            }
            Self::DeclaredLateralFootprintLost => {
                "check_lateral_footprint_do_not_treat_edge_or_point_as_face_contact"
            }
            Self::RawVolumeOverlap => {
                "review_intersecting_bodies_declaration_cannot_remove_intrusion"
            }
            Self::RawUndeclaredFaceContact => {
                "review_unexpected_join_do_not_infer_a_support_declaration"
            }
            Self::RawBoundaryDimensionChanged => "review_the_pair_in_the_original_model",
            Self::InvalidBindingOrUnsupported => "check_archive_binding_units_shape_and_placement",
        }
    }
}

fn contact_dimension(x: [std::cmp::Ordering; 3]) -> &'static str {
    use std::cmp::Ordering::{Equal, Less};
    if x.contains(&Less) {
        return "disjoint";
    }
    ["volume", "face", "edge", "point"][x.iter().filter(|&&c| c == Equal).count()]
}

fn issue_body(key: (&str, &str), b: &Body, face: Option<&str>) -> Value {
    json!({
        "instance_key": key.0, "body_id": key.1,
        "native_instance_id": b.native_instance_id, "native_object_id": b.native_object_id,
        "native_definition_id": b.native_definition_id, "face_id": face,
    })
}

fn pair_issue(
    issue: SupportIssue,
    ak: (&str, &str),
    a: &Body,
    bk: (&str, &str),
    b: &Body,
    declared: bool,
    signed_gap: Option<Q>,
) -> Result<Value> {
    use std::cmp::Ordering::Equal;
    let n = kind(a.nominal, b.nominal);
    let q = kind(a.actual, b.actual);
    let raw_axis = if contact_dimension(q) == "face" {
        q.iter().position(|&x| x == Equal)
    } else {
        None
    };
    let (fa, fb) = if signed_gap.is_some() {
        (Some(a.high_face.as_str()), Some(b.low_face.as_str()))
    } else if let Some(j) = raw_axis {
        if a.actual.hi[j] == b.actual.lo[j] {
            (a.high_faces[j].as_deref(), b.low_faces[j].as_deref())
        } else {
            (a.low_faces[j].as_deref(), b.high_faces[j].as_deref())
        }
    } else {
        // A volume overlap, edge or point has no single opposing face pair.
        (None, None)
    };
    let mut spans = Vec::new();
    for j in 0..3 {
        let s = a.actual.hi[j]
            .min(b.actual.hi[j])
            .checked_sub(a.actual.lo[j].max(b.actual.lo[j]))
            .ok_or_else(|| fail("native support diagnostic span overflow"))?;
        spans.push(tick(s)?.to_string());
    }
    let gap = signed_gap.map(tick).transpose()?.map(|n| n.to_string());
    Ok(json!({
        "classification": issue, "suggested_action": issue.action(), "declared": declared,
        "pair": [issue_body(ak, a, fa), issue_body(bk, b, fb)],
        "nominal_contact_dimension": contact_dimension(n), "raw_contact_dimension": contact_dimension(q),
        "raw_contact_axis": raw_axis.map(|j| ["x","y","z"][j]),
        "signed_z_gap_ticks": gap,
        "intersection_span_ticks": {"x":spans[0],"y":spans[1],"z":spans[2]}
    }))
}

#[cfg(test)]
pub(crate) fn verify_native_support(
    graph_cp: &[u8],
    stage_cp: &[u8],
    plan: &Value,
) -> Result<Value> {
    verify_native_support_with_diagnostic(graph_cp, stage_cp, plan, &mut None)
}

// The result path and original Fault are unchanged. The optional sidecar is
// produced only for rejected support verification, never a model/draft receipt.
pub(crate) fn verify_native_support_with_diagnostic(
    graph_cp: &[u8],
    stage_cp: &[u8],
    plan: &Value,
    diagnostic: &mut Option<Value>,
) -> Result<Value> {
    *diagnostic = None;
    let mut first_issue = None;
    let result = verify_native_support_inner(graph_cp, stage_cp, plan, &mut first_issue);
    if result.is_err() {
        *diagnostic = Some(json!({
            "schema":"tomoai.native-support-diagnostic/1",
            "state":"cold_native_support_rejected",
            "source_checkpoint_sha256":hash(stage_cp), "checkpoint_sha256":hash(graph_cp),
            "length_tick_unit":"2^-62 m", "details_complete":false,
            "first_issue":first_issue.unwrap_or_else(||json!({
                "classification":SupportIssue::InvalidBindingOrUnsupported,
                "suggested_action":SupportIssue::InvalidBindingOrUnsupported.action()
            })),
            "verified_native_draft_available":false,
            "structural_safety_assessed":false,"project_write_authorized":false
        }));
    }
    result
}

fn verify_native_support_inner(
    graph_cp: &[u8],
    stage_cp: &[u8],
    plan: &Value,
    first_issue: &mut Option<Value>,
) -> Result<Value> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let witness = &plan["declared_support"];
    let v2 = witness["schema"] == "tomoai.component-support-graph/2";
    need(
        plan["schema"] == "tomoai.component-layout-plan/1"
            && plan["execution_authorized"] == false
            && (v2
                || (witness["schema"] == "tomoai.component-support-graph/1"
                    && witness.get("lateral_contacts").is_none()))
            && witness["state"] == "declared_nominal_geometry_checked"
            && witness["raw_geometry_verified"] == false,
        "no bounded nominal support receipt",
    )?;
    let mut manifest = plan["document_manifest_template"].clone();
    need(
        manifest["checkpoint_sha256"].is_null(),
        "prebound support manifest",
    )?;
    manifest["checkpoint_sha256"] = json!(hash(stage_cp));
    let doc_plan = crate::reference_document_assembly::prepare(
        &serde_json::to_vec(&manifest).map_err(|_| fail("invalid support manifest"))?,
        stage_cp,
    )?;
    // Checks byte-identical source/definition archives, materials, groups,
    // stable handles and recorded native transforms against this manifest.
    crate::reference_document_assembly::verify(&doc_plan, stage_cp, graph_cp)?;
    let cp = strict_json_bounded_depth(graph_cp, CP_MAX, 32)
        .map_err(|_| fail("invalid cold support document"))?;
    let cursor = cp["cursor"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| fail("bad support cursor"))?;
    let g = arr(&cp["edits"])?
        .get(..cursor)
        .ok_or_else(|| fail("bad support history range"))?
        .iter()
        .rev()
        .find_map(|e| e.get("document"))
        .ok_or_else(|| fail("missing cold support graph"))?;
    need(
        g["schema"] == "tomo.document-graph/1"
            && g["unit_system"] == 4
            && num(&g["metres_per_unit"])? == 1.
            && arr(&cp["current"])?.is_empty(),
        "non-metric or mixed loose-root support document",
    )?;
    need(
        arr(&g["source_omissions"])?.is_empty(),
        "support document has source omissions",
    )?;
    let instances = arr(&g["instances"])?;
    let definitions = arr(&g["definitions"])?;
    let objects = arr(&g["objects"])?;
    let mut translations = BTreeMap::new();
    for p in arr(&manifest["prototypes"])? {
        for i in arr(&p["instances"])? {
            need(
                translations
                    .insert(st(&i["key"])?, parse_mm(&i["translation_mm"])?)
                    .is_none(),
                "duplicate support instance plan",
            )?;
        }
    }
    need(
        translations.len() == instances.len(),
        "support instance coverage",
    )?;
    let mut bodies = BTreeMap::new();
    let world = arr(&plan["world_components"])?;
    need(
        (2..=128).contains(&world.len()),
        "bounded support body count required",
    )?;
    for row in world {
        let inst = st(&row["instance"])?;
        let bid = st(&row["definition_body"])?;
        let i = by_id(instances, &doc_plan["instance_keys"][inst])?;
        let def = by_id(definitions, &i["definition"])?;
        let obj = by_id(objects, &doc_plan["object_keys"][bid])?;
        need(
            i["owner"]["kind"] == "model"
                && i["mode"] == "normal"
                && obj["owner"]["kind"] == "definition"
                && obj["owner"]["id"] == def["id"]
                && arr(&def["members"])?
                    .iter()
                    .filter(|x| **x == obj["id"])
                    .count()
                    == 1
                && obj["geometry"]["kind"] == "definition_entity"
                && obj["geometry"]["entity"]["kind"] == "body",
            "cold support occurrence ownership mismatch",
        )?;
        let dm = *translations
            .get(inst)
            .ok_or_else(|| fail("missing declared support translation"))?;
        let dq = check_matrix(i, dm)?;
        let lo = parse_mm(&row["bounds_mm"]["origin_mm"])?;
        let size = parse_mm(&row["bounds_mm"]["size_mm"])?;
        need(size.iter().all(|&x| x > 0), "nonpositive support dimension")?;
        let hi = std::array::from_fn(|j| lo[j] + size[j]);
        let raw = st(&obj["geometry"]["entity"]["archive"])?;
        let b = actual_body(
            raw,
            bid,
            Span { lo, hi },
            size,
            dm,
            dq,
            st(&i["id"])?,
            st(&obj["id"])?,
            st(&def["id"])?,
        )?;
        need(
            bodies.insert((inst, bid), b).is_none(),
            "duplicate support world row",
        )?;
    }
    // No omitted repeated leaves or inner/nested definitions.
    let mut total = 0;
    for i in instances {
        let d = by_id(definitions, &i["definition"])?;
        total += arr(&d["members"])?.len();
    }
    need(
        total == bodies.len(),
        "cold support occurrence leaf coverage",
    )?;

    let relations = arr(&witness["relations"])?;
    let lateral = if v2 {
        arr(&witness["lateral_contacts"])?
    } else {
        &[]
    };
    need(
        (1..=256).contains(&relations.len().saturating_add(lateral.len())),
        "bounded support relation count",
    )?;
    let mut pairs = BTreeSet::new();
    let mut contact_rows = Vec::new();
    for e in relations {
        let ak = key(&e["support"])?;
        let bk = key(&e["supported"])?;
        let pair = if ak < bk { (ak, bk) } else { (bk, ak) };
        need(
            e["kind"] == "vertical_bearing" && ak != bk && pairs.insert(pair),
            "unsupported/duplicate support edge",
        )?;
        let a = bodies
            .get(&ak)
            .ok_or_else(|| fail("unknown support leaf"))?;
        let b = bodies
            .get(&bk)
            .ok_or_else(|| fail("unknown supported leaf"))?;
        let lo = [
            a.nominal.lo[0].max(b.nominal.lo[0]),
            a.nominal.lo[1].max(b.nominal.lo[1]),
        ];
        let hi = [
            a.nominal.hi[0].min(b.nominal.hi[0]),
            a.nominal.hi[1].min(b.nominal.hi[1]),
        ];
        need(
            kind(a.nominal, b.nominal) == [Greater, Greater, Equal]
                && a.nominal.hi[2] == b.nominal.lo[2]
                && e["nominal_contact_z_mm"] == a.nominal.hi[2]
                && e["nominal_clip_mm"] == json!([lo[0], lo[1], hi[0], hi[1]])
                && e["nominal_area_mm2"]
                    == (i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1])).to_string(),
            "nominal support does not bind to this placement plan",
        )?;
        let gap = b.actual.lo[2]
            .checked_sub(a.actual.hi[2])
            .ok_or_else(|| fail("support gap overflow"))?;
        if gap != Q::ZERO {
            let classification = if gap > Q::ZERO {
                SupportIssue::DeclaredZGap
            } else {
                SupportIssue::DeclaredZOverlap
            };
            *first_issue = pair_issue(classification, ak, a, bk, b, true, Some(gap)).ok();
            return Err(Fault::new(
                ErrorCode::Unsupported,
                format!(
                    "native_support_contact_mismatch: signed Z gap {} * 2^-62 m",
                    tick(gap)?
                ),
            ));
        }
        if kind(a.actual, b.actual) != [Greater, Greater, Equal] {
            *first_issue = pair_issue(
                SupportIssue::DeclaredFootprintLost,
                ak,
                a,
                bk,
                b,
                true,
                Some(gap),
            )
            .ok();
            return Err(fail("cold support footprint area vanished"));
        }
        let mut clip = Vec::new();
        for j in 0..2 {
            clip.push(tick(a.actual.lo[j].max(b.actual.lo[j]))?.to_string());
        }
        for j in 0..2 {
            clip.push(tick(a.actual.hi[j].min(b.actual.hi[j]))?.to_string());
        }
        contact_rows.push(json!({"support":e["support"],"supported":e["supported"],
           "support_face_id":a.high_face,"supported_face_id":b.low_face,
           "support_native_identity":{"instance_id":a.native_instance_id,"object_id":a.native_object_id,"definition_id":a.native_definition_id},
           "supported_native_identity":{"instance_id":b.native_instance_id,"object_id":b.native_object_id,"definition_id":b.native_definition_id},
           "contact_elevation_ticks":tick(a.actual.hi[2])?.to_string(),"clip_xy_ticks":clip,
           "signed_gap_ticks":"0"}));
    }
    let mut lateral_rows = Vec::new();
    for e in lateral {
        let axis = st(&e["axis"])?;
        let j = match axis {
            "x" => 0,
            "y" => 1,
            _ => return Err(fail("invalid lateral normal axis")),
        };
        let k = 1 - j;
        let ak = key(&e["negative_side"])?;
        let bk = key(&e["positive_side"])?;
        let pair = if ak < bk { (ak, bk) } else { (bk, ak) };
        need(
            ak != bk && pairs.insert(pair),
            "duplicate/conflicting lateral contact pair",
        )?;
        let a = bodies
            .get(&ak)
            .ok_or_else(|| fail("unknown negative side of lateral contact"))?;
        let b = bodies
            .get(&bk)
            .ok_or_else(|| fail("unknown positive side of lateral contact"))?;
        let lo = [
            a.nominal.lo[k].max(b.nominal.lo[k]),
            a.nominal.lo[2].max(b.nominal.lo[2]),
        ];
        let hi = [
            a.nominal.hi[k].min(b.nominal.hi[k]),
            a.nominal.hi[2].min(b.nominal.hi[2]),
        ];
        need(
            a.nominal.hi[j] == b.nominal.lo[j]
                && hi[0] > lo[0]
                && hi[1] > lo[1]
                && e["nominal_contact_mm"] == a.nominal.hi[j]
                && e["nominal_clip_mm"] == json!([lo[0], lo[1], hi[0], hi[1]])
                && e["nominal_area_mm2"]
                    == (i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1])).to_string(),
            "nominal lateral contact does not bind to the placed faces",
        )?;
        let gap = b.actual.lo[j]
            .checked_sub(a.actual.hi[j])
            .ok_or_else(|| fail("lateral contact gap overflow"))?;
        let q = kind(a.actual, b.actual);
        let fa = a.high_faces[j]
            .as_deref()
            .ok_or_else(|| fail("missing native positive normal side"))?;
        let fb = b.low_faces[j]
            .as_deref()
            .ok_or_else(|| fail("missing native negative normal side"))?;
        if gap != Q::ZERO || q[k] != Greater || q[2] != Greater {
            let issue = if gap > Q::ZERO {
                SupportIssue::DeclaredLateralGap
            } else if gap < Q::ZERO {
                SupportIssue::DeclaredLateralOverlap
            } else {
                SupportIssue::DeclaredLateralFootprintLost
            };
            let ticks = tick(gap)?.to_string();
            let mut details = pair_issue(issue, ak, a, bk, b, true, None)?;
            details["pair"] = json!([issue_body(ak, a, Some(fa)), issue_body(bk, b, Some(fb))]);
            details["declared_contact_axis"] = json!(axis);
            details["signed_normal_gap_ticks"] = json!(ticks);
            *first_issue = Some(details);
            return Err(Fault::new(ErrorCode::Unsupported,format!(
                "native_support_lateral_mismatch: signed {axis} gap {ticks} * 2^-62 m or tangential footprint lost")));
        }
        let clip = [
            a.actual.lo[k].max(b.actual.lo[k]),
            a.actual.lo[2].max(b.actual.lo[2]),
            a.actual.hi[k].min(b.actual.hi[k]),
            a.actual.hi[2].min(b.actual.hi[2]),
        ]
        .map(|q| tick(q).map(|v| v.to_string()))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        lateral_rows.push(json!({"axis":axis,
            "negative_side":e["negative_side"],"positive_side":e["positive_side"],
            "negative_native_identity":issue_body(ak,a,Some(fa)),
            "positive_native_identity":issue_body(bk,b,Some(fb)),
            "contact_coordinate_ticks":tick(a.actual.hi[j])?.to_string(),
            "clip_ticks":clip,"tangent_axes":[if k==0{"x"}else{"y"},"z"],
            "signed_normal_gap_ticks":"0","load_bearing_assessed":false}));
    }
    let rows: Vec<_> = bodies.iter().collect();
    for (j, (ak, a)) in rows.iter().enumerate() {
        for &(bk, b) in &rows[j + 1..] {
            let n = kind(a.nominal, b.nominal);
            let q = kind(a.actual, b.actual);
            let declared = pairs.contains(&(**ak, *bk));
            let undirected_face = !declared && contact_dimension(q) == "face";
            let (issue, message) = if !q.contains(&Less) && !q.contains(&Equal) {
                (
                    SupportIssue::RawVolumeOverlap,
                    "native support layout has positive material overlap",
                )
            } else if n.contains(&Less) && !q.contains(&Less) {
                (
                    if undirected_face {
                        SupportIssue::RawUndeclaredFaceContact
                    } else {
                        SupportIssue::RawBoundaryDimensionChanged
                    },
                    "cold support gained undeclared boundary contact",
                )
            } else if !n.contains(&Less)
                && (q.contains(&Less)
                    || q.iter().filter(|&&x| x == Equal).count()
                        != n.iter().filter(|&&x| x == Equal).count())
            {
                (
                    if undirected_face {
                        SupportIssue::RawUndeclaredFaceContact
                    } else {
                        SupportIssue::RawBoundaryDimensionChanged
                    },
                    "nominal/native support contact dimensionality differs",
                )
            } else if undirected_face {
                (
                    SupportIssue::RawUndeclaredFaceContact,
                    "undeclared native face-area contact",
                )
            } else {
                continue;
            };
            *first_issue = pair_issue(issue, **ak, a, *bk, b, declared, None).ok();
            return Err(fail(message));
        }
    }
    let anchors = arr(&witness["anchors"])?;
    need(
        !anchors.is_empty() && anchors.len() <= bodies.len(),
        "bounded nominal anchors required",
    )?;
    for a in anchors {
        need(
            bodies.contains_key(&key(a)?),
            "nominal anchor absent from cold graph",
        )?;
    }
    let mut out = json!({"schema":"tomoai.native-support-contact-proof/1","state":"cold_native_contact_verified",
        "source_checkpoint_sha256":hash(stage_cp),"checkpoint_sha256":hash(graph_cp),
        "scope":"vertical_rectangular_paired_face_contacts","length_tick_unit":"2^-62 m",
        "anchors_nominal_only":witness["anchors"],"relations":contact_rows,"clip_xy_ticks_order":["lo_x","lo_y","hi_x","hi_y"],
        "structural_safety_assessed":false,"survey_verified":false,"project_write_authorized":false});
    if v2 {
        out["schema"] = json!("tomoai.native-support-contact-proof/2");
        out["scope"] = json!("explicit_vertical_and_lateral_rectangular_face_contacts");
        out["lateral_contacts"] = json!(lateral_rows);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "native_support_graph_tests.rs"]
mod tests;
