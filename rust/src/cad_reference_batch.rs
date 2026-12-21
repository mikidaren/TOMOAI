//! Pure typed handoff for explicitly selected public CAD diagnostic line
//! fragments. No file/host access, no permission and no native layer creation.
//! Input coordinates are already metres; neither transform nor healing occurs.
use crate::{
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::{select_cad_reference_lines, CadReferenceProposal, CadReferenceSelection},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;

const BATCH_SCHEMA: &str = "tomo.cli.kernel-batch/1";
const MAX_COMMANDS: usize = 256;

fn invalid(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Command {
    Line {
        id: String,
        start: Point,
        end: Point,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Batch {
    schema: &'static str,
    expected_revision: u64,
    commands: Vec<Command>,
}

/// Explicit line-to-new-entity map. The ID is allocated for the isolated
/// fixture, not reused from the CAD handle or claimed to persist in DXF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadReferenceBinding {
    pub selection: CadReferenceSelection,
    pub entity_id: String,
}

/// Output-only description; cannot be supplied from arbitrary JSON.
/// Publication, geometry validation, and actual user confirmation are outside
/// this module. Each native line command has its own history edit, not one
/// undo step for the batch.
#[derive(Debug, Clone, PartialEq)]
pub struct CadReferenceBatchPlan {
    proposal: CadReferenceProposal,
    bindings: Vec<CadReferenceBinding>,
    batch: Batch,
}

impl CadReferenceBatchPlan {
    pub fn proposal(&self) -> &CadReferenceProposal {
        &self.proposal
    }
    pub fn bindings(&self) -> &[CadReferenceBinding] {
        &self.bindings
    }
    /// A native CLI payload only. Its expected revision is always zero.
    /// Caller must use a genuinely new isolated checkpoint and independently
    /// verify actual native readback. Never apply to an existing project.
    pub fn batch_json(&self) -> Result<String> {
        serde_json::to_string(&self.batch).map_err(|_| invalid("无法编码 CAD 参考线批次"))
    }
    pub fn expected_revision(&self) -> u64 {
        self.batch.expected_revision
    }
    pub fn command_count(&self) -> usize {
        self.batch.commands.len()
    }
}

/// Re-derive against the exact supplied source/report receipt and selections.
/// This binds byte identity, not source authenticity, geometric design
/// semantics, permission to execute, or a complete import. The prefix is
/// supplied by an isolated fixture allocator; no CAD handle becomes an ID.
pub fn bind_cad_reference_batch(
    raw: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selections: &[CadReferenceSelection],
    proposal: &CadReferenceProposal,
    id_prefix: &str,
) -> Result<CadReferenceBatchPlan> {
    if !(1..=MAX_COMMANDS).contains(&selections.len()) {
        return Err(invalid("参考线批次必须包含 1 至 256 个明示片段"));
    }
    if id_prefix.is_empty()
        || id_prefix.len() > 32
        || !id_prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid("隔离参考线实体 ID 前缀无效"));
    }
    let checked = select_cad_reference_lines(raw, evidence, selections)?;
    if &checked != proposal {
        return Err(invalid("CAD 参考线提议与原始证据及明示选择不一致"));
    }
    if checked.lines.len() != selections.len() {
        return Err(invalid("CAD 参考线提议未保留全部明示选择"));
    }
    // New IDs are selection-order slots, independent of original handles,
    // ordinals, layer labels and occurrence paths.
    let mut commands = Vec::with_capacity(checked.lines.len());
    let mut bindings = Vec::with_capacity(checked.lines.len());
    for (i, line) in checked.lines.iter().enumerate() {
        let id = format!("{id_prefix}-{}", i + 1);
        commands.push(Command::Line {
            id: id.clone(),
            start: line.start_m.into(),
            end: line.end_m.into(),
        });
        bindings.push(CadReferenceBinding {
            selection: line.selection,
            entity_id: id,
        });
    }
    Ok(CadReferenceBatchPlan {
        proposal: checked,
        bindings,
        batch: Batch {
            schema: BATCH_SCHEMA,
            expected_revision: 0,
            commands,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad_reference::select_cad_reference_lines;
    use serde_json::Value;

    const RAW: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    const SOURCE_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
    const REPORT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";

    fn evidence() -> CadDiagnosticEvidence<'static> {
        CadDiagnosticEvidence {
            source_sha256: Some(SOURCE_SHA),
            report_sha256: Some(REPORT_SHA),
            source_bytes: Some(SOURCE),
        }
    }
    fn key(source_ordinal: usize, fragment_index: usize) -> CadReferenceSelection {
        CadReferenceSelection {
            source_ordinal,
            fragment_index,
        }
    }

    #[test]
    fn actual_two_source_fragments_are_line_only_new_isolated_commands() {
        let keys = [key(12, 0), key(116, 0)];
        let ev = evidence();
        let proposal = select_cad_reference_lines(RAW, &ev, &keys).unwrap();
        let plan = bind_cad_reference_batch(RAW, &ev, &keys, &proposal, "fixture-ref").unwrap();
        let batch: Value = serde_json::from_str(&plan.batch_json().unwrap()).unwrap();
        assert_eq!(batch["schema"], BATCH_SCHEMA);
        assert_eq!(batch["expected_revision"], 0);
        assert_eq!(plan.command_count(), 2);
        assert_eq!(plan.expected_revision(), 0);
        assert_eq!(plan.proposal(), &proposal);
        for (i, line) in proposal.lines.iter().enumerate() {
            let command = &batch["commands"][i];
            assert_eq!(command.as_object().unwrap().len(), 4);
            assert_eq!(command["type"], "line");
            assert_eq!(command["id"], format!("fixture-ref-{}", i + 1));
            assert_eq!(plan.bindings()[i].selection, line.selection);
            assert_eq!(command["id"], plan.bindings()[i].entity_id);
            for (name, p) in [("start", line.start_m), ("end", line.end_m)] {
                for (axis, value) in ["x", "y", "z"].into_iter().zip(p) {
                    assert_eq!(
                        command[name][axis].as_f64().unwrap().to_bits(),
                        value.to_bits()
                    );
                }
            }
        }
    }

    #[test]
    fn actual_explicit_149_fragment_fixture_preserves_selection_not_wall_semantics() {
        // Frozen public fixture keys. No production layer-name selector.
        // The source rows are geometrical drawing fragments, not 3D walls.
        let keys: Vec<_> = [
            (2, 0),
            (2, 1),
            (2, 2),
            (2, 3),
            (4, 0),
            (4, 1),
            (4, 2),
            (4, 3),
            (6, 0),
            (6, 1),
            (6, 2),
            (6, 3),
            (8, 0),
            (8, 1),
            (8, 2),
            (8, 3),
            (10, 0),
            (10, 1),
            (10, 2),
            (10, 3),
            (12, 0),
            (13, 0),
            (14, 0),
            (15, 0),
            (16, 0),
            (17, 0),
            (18, 0),
            (19, 0),
            (20, 0),
            (20, 1),
            (20, 2),
            (20, 3),
            (22, 0),
            (22, 1),
            (22, 2),
            (22, 3),
            (24, 0),
            (24, 1),
            (24, 2),
            (24, 3),
            (26, 0),
            (27, 0),
            (28, 0),
            (29, 0),
            (30, 0),
            (30, 1),
            (30, 2),
            (30, 3),
            (32, 0),
            (32, 1),
            (32, 2),
            (32, 3),
            (34, 0),
            (34, 1),
            (34, 2),
            (34, 3),
            (36, 0),
            (36, 1),
            (36, 2),
            (36, 3),
            (38, 0),
            (39, 0),
            (40, 0),
            (41, 0),
            (42, 0),
            (43, 0),
            (44, 0),
            (44, 1),
            (44, 2),
            (44, 3),
            (46, 0),
            (46, 1),
            (46, 2),
            (46, 3),
            (48, 0),
            (48, 1),
            (48, 2),
            (48, 3),
            (50, 0),
            (51, 0),
            (52, 0),
            (53, 0),
            (54, 0),
            (54, 1),
            (54, 2),
            (54, 3),
            (56, 0),
            (56, 1),
            (56, 2),
            (56, 3),
            (58, 0),
            (58, 1),
            (58, 2),
            (58, 3),
            (60, 0),
            (60, 1),
            (60, 2),
            (60, 3),
            (62, 0),
            (63, 0),
            (64, 0),
            (65, 0),
            (66, 0),
            (67, 0),
            (68, 0),
            (68, 1),
            (68, 2),
            (68, 3),
            (70, 0),
            (70, 1),
            (70, 2),
            (70, 3),
            (72, 0),
            (73, 0),
            (74, 0),
            (74, 1),
            (74, 2),
            (74, 3),
            (76, 0),
            (76, 1),
            (76, 2),
            (76, 3),
            (78, 0),
            (79, 0),
            (80, 0),
            (80, 1),
            (80, 2),
            (80, 3),
            (82, 0),
            (82, 1),
            (82, 2),
            (82, 3),
            (84, 0),
            (85, 0),
            (86, 0),
            (86, 1),
            (86, 2),
            (86, 3),
            (88, 0),
            (88, 1),
            (88, 2),
            (88, 3),
            (90, 0),
            (90, 1),
            (90, 2),
            (90, 3),
            (92, 0),
            (93, 0),
            (264, 0),
        ]
        .into_iter()
        .map(|(ordinal, fragment)| key(ordinal, fragment))
        .collect();
        let ev = evidence();
        let proposal = select_cad_reference_lines(RAW, &ev, &keys).unwrap();
        let plan = bind_cad_reference_batch(RAW, &ev, &keys, &proposal, "ref149").unwrap();
        assert_eq!(plan.command_count(), 149);
        assert_eq!(plan.proposal().diagnostic.omitted_records, 67);
        assert_eq!(plan.proposal().unselected_fragment_count, 293);
        assert_eq!(plan.bindings().len(), 149);
        let selection: std::collections::BTreeSet<_> = keys.into_iter().collect();
        assert_eq!(
            plan.bindings()
                .iter()
                .map(|x| x.selection)
                .collect::<std::collections::BTreeSet<_>>(),
            selection
        );
        assert!(plan
            .proposal()
            .lines
            .iter()
            .all(|line| line.source_layer == "A-WALL"));
        let batch: Value = serde_json::from_str(&plan.batch_json().unwrap()).unwrap();
        assert_eq!(batch["commands"].as_array().unwrap().len(), 149);
        for (i, line) in proposal.lines.iter().enumerate() {
            let command = &batch["commands"][i];
            assert_eq!(command["type"], "line");
            for (name, p) in [("start", line.start_m), ("end", line.end_m)] {
                for (axis, value) in ["x", "y", "z"].into_iter().zip(p) {
                    assert_eq!(
                        command[name][axis].as_f64().unwrap().to_bits(),
                        value.to_bits()
                    );
                }
            }
        }
    }

    #[test]
    fn refusal_never_silently_filters_or_trusts_changed_proposal() {
        let keys = [key(12, 0), key(116, 0)];
        let ev = evidence();
        let proposal = select_cad_reference_lines(RAW, &ev, &keys).unwrap();
        for prefix in ["", "../x", "a/b", "a b", "a\n", "线"] {
            assert!(bind_cad_reference_batch(RAW, &ev, &keys, &proposal, prefix).is_err());
        }
        assert!(bind_cad_reference_batch(RAW, &ev, &[], &proposal, "fixture").is_err());
        assert!(
            bind_cad_reference_batch(RAW, &ev, &vec![keys[0]; 257], &proposal, "fixture").is_err()
        );
        assert!(
            bind_cad_reference_batch(RAW, &ev, &[keys[0], keys[0]], &proposal, "fixture").is_err()
        );
        assert!(bind_cad_reference_batch(RAW, &ev, &[key(205, 0)], &proposal, "fixture").is_err());
        assert!(bind_cad_reference_batch(RAW, &ev, &[key(202, 0)], &proposal, "fixture").is_err());
        assert!(bind_cad_reference_batch(
            RAW,
            &CadDiagnosticEvidence::default(),
            &keys,
            &proposal,
            "fixture"
        )
        .is_err());

        let mut changed = proposal.clone();
        changed.lines[0].start_m[0] += 1.;
        assert!(bind_cad_reference_batch(RAW, &ev, &keys, &changed, "fixture").is_err());
        let mut changed = proposal.clone();
        changed.lines[0].source_layer = "invented-layer".into();
        assert!(bind_cad_reference_batch(RAW, &ev, &keys, &changed, "fixture").is_err());
        let mut changed = RAW.to_vec();
        changed.push(b' ');
        assert!(bind_cad_reference_batch(&changed, &ev, &keys, &proposal, "fixture").is_err());
    }
}
