//! Read-only bridge for an explicitly supplied, byte-bound native wall
//! archive. Produces a conditional mm command, never a live selection,
//! permission, verified host binding or an automatically executed edit.
use crate::{
    opening_contract::{validate_move_opening, MoveOpeningIntent},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
const MAX_ARCHIVE: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ExplicitOpeningRef<'a> {
    pub body_id: &'a str,
    pub entry_face: &'a str,
    pub exit_face: &'a str,
    pub entry_rim: &'a str,
    pub exit_rim: &'a str,
    pub body_archive_sha256: &'a str,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NativeOpeningReview {
    Candidate {
        command: Value,
        body_archive_sha256: String,
        target_x_mm: [i64; 2],
        executable: bool,
        requires_native_prepare: bool,
        scope: &'static str,
    },
    Conflict {
        target_x_mm: [i64; 2],
        left_overrun_mm: u64,
        right_overrun_mm: u64,
        touches_wall_end: bool,
        executable: bool,
        body_archive_sha256: String,
        scope: &'static str,
    },
}
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "native opening source archive or explicit source binding not certified",
    )
}
fn digest(raw: &[u8]) -> String {
    use std::fmt::Write;
    let mut h = String::with_capacity(64);
    for b in Sha256::digest(raw).iter() {
        write!(&mut h, "{b:02x}").expect("String formatting infallible");
    }
    h
}
fn row<'a>(v: &'a Value, id: &str) -> Result<&'a Value> {
    let mut matches = v
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .filter(|r| r["id"] == id);
    let found = matches.next().ok_or_else(bad)?;
    if matches.next().is_some() {
        return Err(bad());
    }
    Ok(found)
}
fn s(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(bad)
}
fn dot_axis(v: &Value, expect: [f64; 3]) -> bool {
    ["x", "y", "z"]
        .iter()
        .zip(expect)
        .all(|(k, n)| v[*k].as_f64() == Some(n))
}
fn mm(v: &Value) -> Result<i64> {
    let x = v.as_f64().ok_or_else(bad)?;
    let n = (x * 1000.).round();
    if !n.is_finite() || n.abs() > 1_000_000_000. || n / 1000. != x {
        return Err(bad());
    }
    Ok(n as i64)
}
fn point(v: &Value) -> Result<[i64; 3]> {
    Ok([mm(&v["x"])?, mm(&v["y"])?, mm(&v["z"])?])
}
fn rim(body: &Value, loop_id: &str) -> Result<Vec<[i64; 3]>> {
    let l = row(&body["loops"], loop_id)?;
    let ids = l["coedges"]
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(bad)?;
    let mut ends = Vec::new();
    for id in ids {
        let c = row(&body["coedges"], s(id)?)?;
        let e = row(&body["edges"], s(&c["edge"])?)?;
        if e["curve"]["kind"] != "line" {
            return Err(bad());
        }
        let (a, b) = (s(&e["start"])?, s(&e["end"])?);
        let p = point(&row(&body["vertices"], a)?["position"])?;
        let q = point(&row(&body["vertices"], b)?["position"])?;
        if point(&e["curve"]["start"])? != p || point(&e["curve"]["end"])? != q {
            return Err(bad());
        }
        ends.push(match s(&c["orientation"])? {
            "forward" => (p, q),
            "reversed" => (q, p),
            _ => return Err(bad()),
        });
    }
    if (0..4).any(|i| ends[i].1 != ends[(i + 1) % 4].0) {
        return Err(bad());
    }
    let points: Vec<_> = ends.into_iter().map(|x| x.0).collect();
    if points.iter().collect::<BTreeSet<_>>().len() != 4 {
        return Err(bad());
    }
    Ok(points)
}
fn bounds(points: &[[i64; 3]]) -> Result<([i64; 3], [i64; 3])> {
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if points.is_empty() {
        return Err(bad());
    }
    Ok((lo, hi))
}
pub fn review_opening_mm(
    raw: &[u8],
    reference: &ExplicitOpeningRef<'_>,
    intent: &MoveOpeningIntent,
) -> Result<NativeOpeningReview> {
    validate_move_opening(intent)?;
    let displacement = intent.delta_mm[0];
    if displacement.fract() != 0. || displacement.abs() > 1_000_000_000. {
        return Err(bad());
    }
    if raw.is_empty() || raw.len() > MAX_ARCHIVE || digest(raw) != reference.body_archive_sha256 {
        return Err(bad());
    }
    let v = strict_json_bounded(raw, MAX_ARCHIVE).map_err(|_| bad())?;
    if v["schema"] != "tomo.brep/2"
        || v["id"] != reference.body_id
        || reference.entry_face == reference.exit_face
        || reference.entry_rim == reference.exit_rim
    {
        return Err(bad());
    }
    let placement = &v["placement"];
    if !dot_axis(&placement["x_axis"], [1., 0., 0.])
        || !dot_axis(&placement["y_axis"], [0., 1., 0.])
        || !dot_axis(&placement["normal"], [0., 0., 1.])
    {
        return Err(bad());
    }
    if point(&placement["origin"])? != [0, 0, 0] {
        return Err(bad());
    }
    let shells = v["shells"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or_else(bad)?;
    if shells[0]["kind"] != "outer" || shells[0]["faces"].as_array().map(Vec::len) != Some(10) {
        return Err(bad());
    }
    let entry = row(&v["faces"], reference.entry_face)?;
    let exit = row(&v["faces"], reference.exit_face)?;
    let ef = &entry["surface"]["frame"];
    let xf = &exit["surface"]["frame"];
    if entry["orientation"] != "forward"
        || exit["orientation"] != "forward"
        || entry["surface"]["kind"] != "plane"
        || exit["surface"]["kind"] != "plane"
        || !dot_axis(&ef["normal"], [0., 1., 0.])
        || !dot_axis(&xf["normal"], [0., -1., 0.])
        || !dot_axis(&ef["x_axis"], [0., 0., 1.])
        || !dot_axis(&ef["y_axis"], [1., 0., 0.])
        || entry["inner_loops"] != json!([reference.entry_rim])
        || exit["inner_loops"] != json!([reference.exit_rim])
    {
        return Err(bad());
    }
    let a = rim(&v, reference.entry_rim)?;
    let b = rim(&v, reference.exit_rim)?;
    let (lo, hi) = bounds(&a)?;
    let (bl, bh) = bounds(&b)?;
    if lo[0] != bl[0]
        || hi[0] != bh[0]
        || lo[2] != bl[2]
        || hi[2] != bh[2]
        || lo[1] != hi[1]
        || bl[1] != bh[1]
        || lo[1] <= bl[1]
    {
        return Err(bad());
    }
    for points in [&a, &b] {
        for x in [lo[0], hi[0]] {
            for z in [lo[2], hi[2]] {
                if points.iter().filter(|p| p[0] == x && p[2] == z).count() != 1 {
                    return Err(bad());
                }
            }
        }
    }
    let outer = v["vertices"]
        .as_array()
        .filter(|r| r.len() == 16)
        .ok_or_else(bad)?
        .iter()
        .map(|r| point(&r["position"]))
        .collect::<Result<Vec<_>>>()?;
    let (wall_min, wall_max) = bounds(&outer)?;
    if lo[1] != wall_max[1]
        || bl[1] != wall_min[1]
        || lo[0] <= wall_min[0]
        || hi[0] >= wall_max[0]
        || lo[2] <= wall_min[2]
        || hi[2] >= wall_max[2]
    {
        return Err(bad());
    }
    let target = [
        lo[0].checked_add(displacement as i64).ok_or_else(bad)?,
        hi[0].checked_add(displacement as i64).ok_or_else(bad)?,
    ];
    let left = (wall_min[0] - target[0]).max(0) as u64;
    let right = (target[1] - wall_max[0]).max(0) as u64;
    let touches = target[0] == wall_min[0] || target[1] == wall_max[0];
    if left > 0 || right > 0 || touches {
        return Ok(NativeOpeningReview::Conflict {
            target_x_mm: target,
            left_overrun_mm: left,
            right_overrun_mm: right,
            touches_wall_end: touches,
            executable: false,
            body_archive_sha256: reference.body_archive_sha256.into(),
            scope: "explicit_archive_coordinate_review_only",
        });
    }
    Ok(NativeOpeningReview::Candidate {
        command: json!({"type":"move_planar_wall_opening_mm","body":reference.body_id,
        "entry_face":reference.entry_face,"exit_face":reference.exit_face,"outer_rim":reference.entry_rim,
        "displacement_mm":[0,displacement as i64]}),
        body_archive_sha256: reference.body_archive_sha256.into(),
        target_x_mm: target,
        executable: false,
        requires_native_prepare: true,
        scope: "explicit_archive_coordinate_review_only",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const RAW: &[u8] =
        include_bytes!("../../benchmarks/results/hst3-original-opening/original-W0.archive.json");
    fn reference<'a>(sha: &'a str) -> ExplicitOpeningRef<'a> {
        ExplicitOpeningRef {
            body_id: "W0",
            entry_face: "f3",
            exit_face: "f2",
            entry_rim: "W0-window",
            exit_rim: "wall-opening:9:W0-window:exit",
            body_archive_sha256: sha,
        }
    }
    #[test]
    fn original_pilot_intents_bind_to_actual_native_mm_command() {
        let hash = digest(RAW);
        let r = reference(&hash);
        let w = crate::opening_planner::plan_move_opening(
            "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。",
        );
        let crate::opening_planner::OpeningPlan::Proposal { intent, .. } = w else {
            panic!("actual pilot intent not recognized")
        };
        let expected: Value = serde_json::from_slice(include_bytes!(
            "../../benchmarks/results/hst3-original-opening/actual-w1-batch.json"
        ))
        .unwrap();
        let NativeOpeningReview::Candidate {
            command,
            target_x_mm,
            executable,
            ..
        } = review_opening_mm(RAW, &r, &intent).unwrap()
        else {
            panic!("expected candidate")
        };
        assert_eq!(command, expected["commands"][0]);
        assert_eq!(target_x_mm, [1800, 3300]);
        assert!(!executable);
        let w2 = crate::opening_planner::plan_move_opening(
            "把选中墙的窗洞沿世界 +X 整体移 6 米，保持单个四边封闭的窗洞、原尺寸和墙外边界。",
        );
        let crate::opening_planner::OpeningPlan::Proposal { intent: w2, .. } = w2 else {
            panic!("original W2 intent")
        };
        let w2 = review_opening_mm(RAW, &r, &w2).unwrap();
        assert_eq!(
            w2,
            NativeOpeningReview::Conflict {
                target_x_mm: [7200, 8700],
                left_overrun_mm: 0,
                right_overrun_mm: 700,
                touches_wall_end: false,
                executable: false,
                body_archive_sha256: hash.clone(),
                scope: "explicit_archive_coordinate_review_only",
            }
        );
        let mut r = reference(&hash);
        r.entry_rim = "not-owned";
        assert!(review_opening_mm(RAW, &r, &intent).is_err());
    }
    #[test]
    fn same_id_mutation_or_missing_shell_is_not_live_authority() {
        let hash = digest(RAW);
        assert!(review_opening_mm(
            RAW,
            &reference(&"0".repeat(64)),
            &MoveOpeningIntent::new([600., 0., 0.])
        )
        .is_err());
        let mut v: Value = serde_json::from_slice(RAW).unwrap();
        v["placement"]["origin"]["x"] = json!(2.);
        let changed = serde_json::to_vec(&v).unwrap();
        assert!(review_opening_mm(
            &changed,
            &reference(&digest(&changed)),
            &MoveOpeningIntent::new([600., 0., 0.])
        )
        .is_err());
        let mut v: Value = serde_json::from_slice(RAW).unwrap();
        v.as_object_mut().unwrap().remove("shells");
        let changed = serde_json::to_vec(&v).unwrap();
        assert!(review_opening_mm(
            &changed,
            &reference(&digest(&changed)),
            &MoveOpeningIntent::new([600., 0., 0.])
        )
        .is_err());
        assert!(matches!(
            review_opening_mm(
                RAW,
                &reference(&hash),
                &MoveOpeningIntent::new([-1200., 0., 0.])
            )
            .unwrap(),
            NativeOpeningReview::Conflict {
                touches_wall_end: true,
                executable: false,
                ..
            }
        ));
    }
}
