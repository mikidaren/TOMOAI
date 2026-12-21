//! Pure native batch description for a source-bound conceptual site prism.
//! No CAD execution, permission, or source/ground/pilotis verification.
use crate::{
    site_profile::{propose_conceptual_prism, ConceptualPrismProposal, ConceptualScope},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use std::collections::BTreeSet;
const SCHEMA: &str = "tomo.cli.kernel-batch/1";
const MAX_SEGMENTS: usize = 256;
const MAX_METRES: f64 = 2001.;
fn invalid(msg: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, msg)
}
fn unsupported(msg: &str) -> Fault {
    Fault::new(ErrorCode::Unsupported, msg)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConceptGroundAssumption {
    LocalZeroUnknownActualGroundAndPilotis,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConceptHeightAssumption {
    ReportedHeightSolidPrismOnly,
}
/// Explicit descriptive choices, NOT execution authorization or actual site elevation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConceptExtrusionAssumptions {
    pub ground: ConceptGroundAssumption,
    pub height: ConceptHeightAssumption,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct P3 {
    x: f64,
    y: f64,
    z: f64,
}
const fn p3(x: f64, y: f64, z: f64) -> P3 {
    P3 { x, y, z }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct Frame {
    origin: P3,
    x_axis: P3,
    y_axis: P3,
    normal: P3,
}
const XY: Frame = Frame {
    origin: p3(0., 0., 0.),
    x_axis: p3(1., 0., 0.),
    y_axis: p3(0., 1., 0.),
    normal: p3(0., 0., 1.),
};
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Segment {
    Line { start: [f64; 2], end: [f64; 2] },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Profile {
    frame: Frame,
    outer: Vec<Segment>,
    holes: Vec<Vec<Segment>>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Command {
    ExtrudeProfileOptions {
        id: String,
        profile: Profile,
        direction: P3,
        distance: f64,
        both_sides: bool,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Batch {
    schema: &'static str,
    expected_revision: u64,
    commands: [Command; 1],
}
/// Output-only typed native batch; no mutable or input-deserializable command.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteProfileBatchPlan {
    proposal: ConceptualPrismProposal,
    body_id: String,
    assumptions: ConceptExtrusionAssumptions,
    batch: Batch,
}
impl SiteProfileBatchPlan {
    pub fn proposal(&self) -> &ConceptualPrismProposal {
        &self.proposal
    }
    pub fn body_id(&self) -> &str {
        &self.body_id
    }
    pub fn assumptions(&self) -> ConceptExtrusionAssumptions {
        self.assumptions
    }
    pub fn batch_json(&self) -> Result<String> {
        serde_json::to_string(&self.batch).map_err(|_| invalid("无法编码概念轮廓拉伸批次"))
    }
}
fn grid_index(v: f64) -> Result<i64> {
    if !v.is_finite() || v.abs() > MAX_METRES {
        return Err(invalid("概念坐标超出有限范围"));
    }
    let q = v * 1024.;
    if q.fract() != 0. || q / 1024. != v {
        return Err(unsupported("坐标不是精确1/1024米网格"));
    }
    Ok(q as i64)
}
fn outer_segments(vertices: &[[f64; 2]]) -> Result<Vec<Segment>> {
    let n = vertices.len();
    if !(3..=MAX_SEGMENTS).contains(&n) {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "轮廓超出原生拉伸边数范围",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut ticks = Vec::with_capacity(n);
    for p in vertices {
        let t = [grid_index(p[0])?, grid_index(p[1])?];
        if !seen.insert(t) {
            return Err(invalid("量化轮廓存在重复顶点"));
        }
        ticks.push(t);
    }
    let area2: i128 = (0..n)
        .map(|i| {
            let a = ticks[i];
            let b = ticks[(i + 1) % n];
            a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128
        })
        .sum();
    if area2 == 0 {
        return Err(invalid("量化轮廓面积为零"));
    }
    Ok((0..n)
        .map(|i| Segment::Line {
            start: vertices[i],
            end: vertices[(i + 1) % n],
        })
        .collect())
}
/// Re-run the source producer and require full typed proposal equality. Caller
/// allocates an ID for a genuinely isolated new checkpoint; no active project,
/// source IDs as authority, model scripts, or implicit host write are accepted.
pub fn bind_conceptual_prism(
    raw: &str,
    scope: ConceptualScope,
    proposal: &ConceptualPrismProposal,
    body_id: &str,
    assumptions: ConceptExtrusionAssumptions,
) -> Result<SiteProfileBatchPlan> {
    if !scope.source_geometry_complete
        || scope.source_ring_count != 1
        || scope.reported_part_count != 0
    {
        return Err(unsupported(
            "仅支持单一完整外轮廓；不猜测洞、部件或缺失几何",
        ));
    }
    let checked = propose_conceptual_prism(raw, scope)?;
    if &checked != proposal {
        return Err(invalid("概念轮廓提议与原来源不一致"));
    }
    if checked.execution_authorized
        || checked.ground_elevation_known
        || checked.conceptual_origin_z_m != 0.
    {
        return Err(invalid("概念包络不得声称执行授权或真实地面"));
    }
    if body_id.is_empty()
        || body_id.len() > 64
        || !body_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err(invalid("隔离宿主实体 ID 无效"));
    }
    let h = checked.reported_height_m;
    if h <= 0. || h > 1000. || grid_index(h)? <= 0 {
        return Err(invalid("报告高度必须是正的有限网格长度"));
    }
    if checked.source_node_ids.len() != checked.vertices_m.len()
        || checked
            .source_node_ids
            .iter()
            .collect::<BTreeSet<_>>()
            .len()
            != checked.vertices_m.len()
    {
        return Err(invalid("来源节点与概念轮廓不能一一对应"));
    }
    let outer = outer_segments(&checked.vertices_m)?;
    let profile = Profile {
        frame: XY,
        outer,
        holes: vec![],
    };
    let batch = Batch {
        schema: SCHEMA,
        expected_revision: 0,
        commands: [Command::ExtrudeProfileOptions {
            id: body_id.into(),
            profile,
            direction: p3(0., 0., 1.),
            distance: h,
            both_sides: false,
        }],
    };
    Ok(SiteProfileBatchPlan {
        proposal: checked,
        body_id: body_id.into(),
        assumptions,
        batch,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_closed_native_ring_preserves_nonconvex_nodes() {
        let ring = [[0., 0.], [4., 0.], [4., 2.], [1., 2.], [1., 3.], [0., 3.]];
        let segs = outer_segments(&ring).unwrap();
        assert_eq!(segs.len(), ring.len());
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(
                s,
                &Segment::Line {
                    start: ring[i],
                    end: ring[(i + 1) % ring.len()]
                }
            );
        }
        let b = Batch {
            schema: SCHEMA,
            expected_revision: 0,
            commands: [Command::ExtrudeProfileOptions {
                id: "fixture".into(),
                profile: Profile {
                    frame: XY,
                    outer: segs,
                    holes: vec![],
                },
                direction: p3(0., 0., 1.),
                distance: 56.,
                both_sides: false,
            }],
        };
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(v["commands"][0]["type"], "extrude_profile_options");
        assert_eq!(
            v["commands"][0]["profile"]["outer"][5],
            json!({"kind":"line","start":[0.,3.],"end":[0.,0.]})
        );
        assert_eq!(v["commands"][0]["profile"]["holes"], json!([]));
        assert_eq!(v["commands"][0]["distance"], 56.);
        assert_eq!(v["commands"][0]["both_sides"], false);
    }
    #[test]
    fn no_silent_rounding_or_repeated_closure_vertex() {
        assert_eq!(grid_index(1. / 1024.).unwrap(), 1);
        assert_eq!(grid_index(0.125).unwrap(), 128);
        assert_eq!(grid_index(-0.125).unwrap(), -128);
        for v in [0.1, f64::NAN, f64::INFINITY, MAX_METRES + 1.] {
            assert!(grid_index(v).is_err());
        }
        assert!(outer_segments(&[[0., 0.], [1., 0.], [0., 1.], [0., 0.]]).is_err());
        assert!(outer_segments(&[[0., 0.], [1., 0.], [2., 0.]]).is_err());
        assert!(outer_segments(&vec![[0., 0.]; 257]).is_err());
    }
}
