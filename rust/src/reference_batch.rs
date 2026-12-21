//! Pure description of one isolated nominal envelope. No file/host access,
//! no execution or permission, no claim of actual surveyed building geometry.
use crate::{
    reference_evidence::{
        propose_nominal_envelope, EnvelopeScope, NominalEnvelopeProposal, ReferenceEvidence,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
const SCHEMA: &str = "tomo.cli.kernel-batch/1";
const MAX_MM: u64 = 1_000_000_000;
fn invalid(msg: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, msg)
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct P3 {
    x: f64,
    y: f64,
    z: f64,
}
const fn xyz(x: f64, y: f64, z: f64) -> P3 {
    P3 { x, y, z }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct Placement {
    origin: P3,
    x_axis: P3,
    y_axis: P3,
    normal: P3,
}
const LOCAL_XY: Placement = Placement {
    origin: xyz(0., 0., 0.),
    x_axis: xyz(1., 0., 0.),
    y_axis: xyz(0., 1., 0.),
    normal: xyz(0., 0., 1.),
};
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Command {
    Box {
        id: String,
        placement: Placement,
        width: f64,
        depth: f64,
        height: f64,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Batch {
    schema: &'static str,
    expected_revision: u64,
    commands: [Command; 1],
}
/// Output-only proposal. Fields private: cannot mutate the admitted native
/// command or instantiate it from untrusted JSON. Not acquisition, rights or CAD proof.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceBatchPlan {
    proposal: NominalEnvelopeProposal,
    body_id: String,
    dimensions_m: [f64; 3],
    batch: Batch,
}
impl ReferenceBatchPlan {
    pub fn proposal(&self) -> &NominalEnvelopeProposal {
        &self.proposal
    }
    pub fn body_id(&self) -> &str {
        &self.body_id
    }
    pub fn dimensions_m(&self) -> [f64; 3] {
        self.dimensions_m
    }
    /// Typed native CLI batch only. Caller owns a genuinely new isolated
    /// checkpoint, confirmation, host admission and independent readback.
    pub fn batch_json(&self) -> Result<String> {
        serde_json::to_string(&self.batch).map_err(|_| invalid("无法编码名义包络批次"))
    }
}
fn metres(mm: u64) -> Result<f64> {
    if !(1..=MAX_MM).contains(&mm) {
        return Err(invalid("名义尺寸超出正整数毫米范围"));
    }
    // 1000=125*8: only exact binary64 metres admitted, not rounded source units.
    if mm % 125 != 0 {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "名义尺寸不能精确转换为当前 CAD 米制坐标",
        ));
    }
    Ok((mm / 125) as f64 / 8.)
}
/// `body_id` comes from a trusted isolated fixture/host allocator. Re-derive
/// proposal so caller-edited dimensions, scope or lost caveats cannot bind.
/// This does not verify factual truth or rights of the source.
pub fn bind_nominal_envelope(
    evidence: &ReferenceEvidence,
    proposal: &NominalEnvelopeProposal,
    body_id: &str,
) -> Result<ReferenceBatchPlan> {
    let checked = propose_nominal_envelope(evidence)?;
    if &checked != proposal || checked.scope != EnvelopeScope::ConceptualRectangularEnvelope {
        return Err(invalid("名义包络提议与原参考证据不一致"));
    }
    if body_id.is_empty()
        || body_id.len() > 64
        || !body_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(invalid("隔离宿主实体 ID 无效"));
    }
    let [l, w, h] = checked.dimensions_mm;
    let dimensions_m = [metres(l)?, metres(w)?, metres(h)?];
    let [width, depth, height] = dimensions_m;
    let batch = Batch {
        schema: SCHEMA,
        expected_revision: 0,
        commands: [Command::Box {
            id: body_id.into(),
            placement: LOCAL_XY,
            width,
            depth,
            height,
        }],
    };
    Ok(ReferenceBatchPlan {
        proposal: checked,
        body_id: body_id.into(),
        dimensions_m,
        batch,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference_evidence::{
        DimensionClaim, EnvelopeAxis, EvidenceStatus, SourceCitation, SourcePrecision,
        REFERENCE_EVIDENCE_SCHEMA,
    };
    use serde_json::{json, Value};
    fn fixture() -> ReferenceEvidence {
        ReferenceEvidence {
            schema: REFERENCE_EVIDENCE_SCHEMA.into(),
            subject: "synthetic reference".into(),
            claims: [
                (EnvelopeAxis::Length, 135000, "length"),
                (EnvelopeAxis::Width, 24000, "width"),
                (EnvelopeAxis::Height, 56000, "height"),
            ]
            .into_iter()
            .map(|(axis, value_mm, id)| DimensionClaim {
                claim_id: id.into(),
                axis,
                value_mm,
                precision: SourcePrecision::ReportedNominal,
                status: EvidenceStatus::Reported,
                source: SourceCitation {
                    url: "https://example.org/fixture".into(),
                    title: "Synthetic fixture".into(),
                    retrieved_date: "2026-12-21".into(),
                },
            })
            .collect(),
        }
    }
    #[test]
    fn exact_one_box_wire_preserves_original_caveats() {
        let e = fixture();
        let p = propose_nominal_envelope(&e).unwrap();
        let b = bind_nominal_envelope(&e, &p, "fixture-7").unwrap();
        assert_eq!(b.proposal(), &p);
        assert_eq!(b.body_id(), "fixture-7");
        assert_eq!(b.dimensions_m(), [135., 24., 56.]);
        let actual: Value = serde_json::from_str(&b.batch_json().unwrap()).unwrap();
        assert_eq!(
            actual,
            json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":[{"type":"box","id":"fixture-7","placement":{"origin":{"x":0.,"y":0.,"z":0.},"x_axis":{"x":1.,"y":0.,"z":0.},"y_axis":{"x":0.,"y":1.,"z":0.},"normal":{"x":0.,"y":0.,"z":1.}},"width":135.,"depth":24.,"height":56.}]})
        );
        assert_eq!(p.missing_details.len(), 8);
    }
    #[test]
    fn caller_cannot_change_proposal_or_omit_caveats() {
        let e = fixture();
        let p = propose_nominal_envelope(&e).unwrap();
        for n in 0..4 {
            let mut q = p.clone();
            match n {
                0 => q.dimensions_mm[1] += 125,
                1 => q.subject = "other".into(),
                2 => q.claim_ids.swap(0, 1),
                _ => {
                    q.missing_details.pop();
                }
            }
            assert!(bind_nominal_envelope(&e, &q, "fixture").is_err());
        }
        let mut other = e.clone();
        other.claims[0].value_mm += 125;
        assert!(bind_nominal_envelope(&other, &p, "fixture").is_err());
    }
    #[test]
    fn strict_evidence_and_id_refusals() {
        let e = fixture();
        let p = propose_nominal_envelope(&e).unwrap();
        for id in [
            "",
            "../file",
            "命令",
            "id\0",
            "a b",
            "-x/y",
            &"x".repeat(65),
        ] {
            assert!(bind_nominal_envelope(&e, &p, id).is_err());
        }
        let mut m = e.clone();
        m.claims[0].status = EvidenceStatus::Assumed;
        assert!(bind_nominal_envelope(&m, &p, "fixture").is_err());
        let mut c = e.clone();
        let mut other = c.claims[0].clone();
        other.claim_id = "conflict".into();
        other.value_mm += 125;
        c.claims.push(other);
        assert!(bind_nominal_envelope(&c, &p, "fixture").is_err());
    }
    #[test]
    fn generic_exact_units_only_and_no_rounding() {
        let mut e = fixture();
        e.claims[0].value_mm = 4125;
        e.claims[1].value_mm = 3125;
        e.claims[2].value_mm = 9000;
        e.claims.reverse();
        let p = propose_nominal_envelope(&e).unwrap();
        assert_eq!(
            bind_nominal_envelope(&e, &p, "other")
                .unwrap()
                .dimensions_m(),
            [4.125, 3.125, 9.]
        );
        e.claims[0].value_mm = 9001;
        let p = propose_nominal_envelope(&e).unwrap();
        assert_eq!(
            bind_nominal_envelope(&e, &p, "other").unwrap_err().code,
            ErrorCode::Unsupported
        );
        assert!(metres(0).is_err());
        assert!(metres(MAX_MM + 1).is_err());
        assert_eq!(metres(MAX_MM).unwrap(), 1_000_000.);
    }
}
