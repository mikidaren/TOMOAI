//! Typed isolated native box handoff, rederived from the complete source.
use crate::{
    architectural_reference_box::{
        propose_architectural_reference_box, ArchitecturalReferenceBoxProposal, AssumedHeight,
    },
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
#[derive(Debug, Clone, Copy, Serialize)]
struct Point {
    x: f64,
    y: f64,
    z: f64,
}
impl From<[f64; 3]> for Point {
    fn from([x, y, z]: [f64; 3]) -> Self {
        Self { x, y, z }
    }
}
#[derive(Debug, Serialize)]
struct Placement {
    origin: Point,
    x_axis: Point,
    y_axis: Point,
    normal: Point,
}
#[derive(Debug, Serialize)]
struct BoxCommand {
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'static str,
    placement: Placement,
    width: f64,
    depth: f64,
    height: f64,
}
#[derive(Debug, Serialize)]
struct Batch {
    schema: &'static str,
    expected_revision: u64,
    commands: [BoxCommand; 1],
}
#[derive(Debug, Serialize)]
pub struct IsolatedConceptBatch {
    proposal: ArchitecturalReferenceBoxProposal,
    batch: Batch,
}
impl IsolatedConceptBatch {
    pub fn proposal(&self) -> &ArchitecturalReferenceBoxProposal {
        &self.proposal
    }
    pub fn batch_json(&self) -> Result<String> {
        serde_json::to_string(&self.batch)
            .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "无法编码隔离体量批次"))
    }
    pub fn body_id(&self) -> &str {
        self.batch.commands[0].id
    }
}
fn metres(mm: i64) -> Result<f64> {
    let m = mm as f64 / 1000.;
    if m.mul_add(1000., -(mm as f64)) != 0. {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "体量尺寸不能无损表示为原生米制浮点值",
        ));
    }
    Ok(m)
}
/// A caller-declared concept height is never actual user authorization.
/// No host access, checkpoint or geometry ownership is acquired here.
pub fn bind_isolated_concept_box(
    raw: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selection: &[CadReferenceSelection],
    height: &AssumedHeight,
    candidate: &ArchitecturalReferenceBoxProposal,
) -> Result<IsolatedConceptBatch> {
    let p = propose_architectural_reference_box(raw, evidence, selection, height)?;
    if &p != candidate {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "概念候选与原始来源和假设不一致",
        ));
    }
    let [x, y, z] = p.origin_mm;
    let [w, d, h] = p.dimensions_mm.map(|n| n as i64);
    let origin = [metres(x)?, metres(y)?, metres(z)?];
    let dimensions = [metres(w)?, metres(d)?, metres(h)?];
    for i in 0..3 {
        let end = metres(p.origin_mm[i] + p.dimensions_mm[i] as i64)?;
        if origin[i] + dimensions[i] != end {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "原生坐标端点不能精确保持",
            ));
        }
    }
    let command = BoxCommand {
        kind: "box",
        id: "concept-public-fixture",
        placement: Placement {
            origin: origin.into(),
            x_axis: [1., 0., 0.].into(),
            y_axis: [0., 1., 0.].into(),
            normal: [0., 0., 1.].into(),
        },
        width: dimensions[0],
        depth: dimensions[1],
        height: dimensions[2],
    };
    Ok(IsolatedConceptBatch {
        proposal: p,
        batch: Batch {
            schema: "tomo.cli.kernel-batch/1",
            expected_revision: 0,
            commands: [command],
        },
    })
}
