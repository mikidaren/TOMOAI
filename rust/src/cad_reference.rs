//! Explicit reference LINE fragment selection from a reconciled TOMO3D
//! diagnostic report. Does not parse DXF, infer architecture, allocate IDs,
//! invoke a host, or turn partial coverage into whole-file import.
use crate::{
    cad_diagnostic::{
        assess_cad_diagnostic, CadDiagnosticEvidence, CadDiagnosticResult, CadDiagnosticSummary,
        CadSourceBinding,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_SELECTIONS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CadReferenceSelection {
    pub source_ordinal: usize,
    pub fragment_index: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CadReferenceLine {
    pub selection: CadReferenceSelection,
    pub source_line: usize,
    pub source_kind: String,
    pub source_handle: String,
    pub source_layer: String,
    pub occurrence_path: Vec<usize>,
    pub boundary: Option<[usize; 2]>,
    /// Already normalized metres in the diagnostic. No second unit conversion.
    pub start_m: [f64; 3],
    pub end_m: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CadReferenceSourceInventory {
    pub source_ordinal: usize,
    pub source_line: usize,
    pub source_kind: String,
    pub source_handle: Option<String>,
    pub source_layer: String,
    pub occurrence_path: Vec<usize>,
    pub disposition: String,
    pub omission_reason: Option<String>,
    pub accepted_segments: usize,
    pub selected_fragment_indices: Vec<usize>,
    pub unselected_fragment_indices: Vec<usize>,
}

/// Re-derive from the original report+receipt, not a caller-provided candidate
/// object. Selected lines remain source references, never evidence of walls
/// or a successful import. Geometry and all-source coverage are separate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CadReferenceProposal {
    pub diagnostic: CadDiagnosticSummary,
    pub lines: Vec<CadReferenceLine>,
    pub source_inventory: Vec<CadReferenceSourceInventory>,
    pub selected_fragment_count: usize,
    pub unselected_fragment_count: usize,
    pub executable: bool,
    pub native_geometry_imported: bool,
    pub three_dimensional_model: bool,
}

fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unsupported(s: &str) -> Fault {
    Fault::new(ErrorCode::Unsupported, s)
}
fn unsigned(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|x| usize::try_from(x).ok())
        .ok_or_else(|| invalid("CAD 记录整数无效。"))
}
fn text(v: &Value) -> Result<String> {
    v.as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid("CAD 来源文本字段无效。"))
}
fn optional_text(v: &Value) -> Result<Option<String>> {
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(text(v)?))
    }
}
fn list(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| invalid("CAD 诊断记录数组无效。"))
}
fn object(v: &Value, names: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == names.len() && names.iter().all(|k| o.contains_key(*k)))
}
fn coords(v: &Value) -> Result<[f64; 3]> {
    if !object(v, &["x", "y", "z"]) {
        return Err(invalid("参考线端点必须为严格具名 XYZ 坐标。"));
    }
    let mut p = [0.; 3];
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        p[i] = v[*k]
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| invalid("参考线端点须为有限数值。"))?;
    }
    Ok(p)
}
fn optional_boundary(v: &Value) -> Result<Option<[usize; 2]>> {
    if v.is_null() {
        return Ok(None);
    }
    let a = list(v)?;
    let [lo, hi] = a.as_slice() else {
        return Err(invalid("CAD 边界索引无效。"));
    };
    Ok(Some([unsigned(lo)?, unsigned(hi)?]))
}

/// Reference selection is intentionally partial and requires exact
/// report/source receipt byte matches. Matches are not publisher/host
/// authentication. All omitted and unselected records stay visible.
pub fn select_cad_reference_lines(
    raw: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selections: &[CadReferenceSelection],
) -> Result<CadReferenceProposal> {
    if selections.is_empty() || selections.len() > MAX_SELECTIONS {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "参考线须显式选择 1 至 256 个片段。",
        ));
    }
    let unique: BTreeSet<_> = selections.iter().copied().collect();
    if unique.len() != selections.len() || unique.iter().any(|s| s.source_ordinal == 0) {
        return Err(invalid("参考线来源选择重复或无效。"));
    }
    let CadDiagnosticResult::Report { summary } = assess_cad_diagnostic(raw, Some(evidence))?
    else {
        return Err(unsupported("来源诊断已拒绝，没有可选择参考线。"));
    };
    if summary.identity.source_binding != CadSourceBinding::ReceiptDigestsMatch {
        return Err(unsupported("参考线需要原始文件和诊断回执的双重字节绑定。"));
    }
    // The accounting pass above checks duplicate keys throughout the JSON,
    // named record envelopes, IDs, units, coverage, and fragment ownership.
    // Only now inspect selected geometry payloads; never reserialize them.
    let parsed: Value = serde_json::from_slice(raw).map_err(|_| invalid("CAD 诊断数据无效。"))?;
    let report = &parsed["report"];
    let rows = list(&report["source_records"])?;
    let fragments = list(&report["curves"])?;
    let mut selected_fragments = BTreeMap::new();
    for f in fragments {
        let key = CadReferenceSelection {
            source_ordinal: unsigned(&f["source_record"])?,
            fragment_index: unsigned(&f["segment"])?,
        };
        if unique.contains(&key) {
            selected_fragments.insert(key, f);
        }
    }
    let mut lines = Vec::with_capacity(selections.len());
    let mut selections_by_source = BTreeMap::<usize, BTreeSet<usize>>::new();
    // Preserve caller order exactly; no inferred adjacent or nearest lines.
    for &key in selections {
        let row = rows
            .get(key.source_ordinal - 1)
            .ok_or_else(|| invalid("选择来源序号不存在。"))?;
        let f = selected_fragments
            .get(&key)
            .copied()
            .ok_or_else(|| unsupported("选择片段不存在或未被诊断接纳。"))?;
        let handle = optional_text(&row["handle"])?
            .ok_or_else(|| unsupported("无具名来源 handle，不能生成参考线候选。"))?;
        if row["disposition"] != "accepted" {
            return Err(unsupported("来源记录未接纳。"));
        }
        let c = &f["curve"];
        if c["kind"] != "line" || !object(c, &["kind", "start", "end"]) {
            return Err(unsupported(
                "仅支持真实诊断 Line 母段；不拟合弧、样条或其他曲线。",
            ));
        }
        let domain = &f["domain"];
        if !object(domain, &["min", "max"])
            || domain["min"].as_f64() != Some(0.)
            || domain["max"].as_f64() != Some(1.)
        {
            return Err(unsupported("参考线须使用完整原始单位参数域。"));
        }
        let start_m = coords(&c["start"])?;
        let end_m = coords(&c["end"])?;
        if start_m == end_m || (0..3).any(|k| !(end_m[k] - start_m[k]).is_finite()) {
            return Err(unsupported("参考线退化或超出有限数值范围。"));
        }
        selections_by_source
            .entry(key.source_ordinal)
            .or_default()
            .insert(key.fragment_index);
        lines.push(CadReferenceLine {
            selection: key,
            source_line: unsigned(&row["line"])?,
            source_kind: text(&row["kind"])?,
            source_handle: handle,
            source_layer: text(&row["layer"])?,
            occurrence_path: list(&row["occurrence_path"])?
                .iter()
                .map(unsigned)
                .collect::<Result<Vec<_>>>()?,
            boundary: optional_boundary(&f["boundary"])?,
            start_m,
            end_m,
        });
    }
    let mut source_inventory = Vec::with_capacity(rows.len());
    for row in rows {
        let source_ordinal = unsigned(&row["ordinal"])?;
        let accepted_segments = unsigned(&row["accepted_segments"])?;
        let selected = selections_by_source
            .remove(&source_ordinal)
            .unwrap_or_default();
        let unselected_fragment_indices = (0..accepted_segments)
            .filter(|i| !selected.contains(i))
            .collect();
        source_inventory.push(CadReferenceSourceInventory {
            source_ordinal,
            source_line: unsigned(&row["line"])?,
            source_kind: text(&row["kind"])?,
            source_handle: optional_text(&row["handle"])?,
            source_layer: text(&row["layer"])?,
            occurrence_path: list(&row["occurrence_path"])?
                .iter()
                .map(unsigned)
                .collect::<Result<Vec<_>>>()?,
            disposition: text(&row["disposition"])?,
            omission_reason: optional_text(&row["reason"])?,
            accepted_segments,
            selected_fragment_indices: selected.into_iter().collect(),
            unselected_fragment_indices,
        });
    }
    let selected_fragment_count = lines.len();
    let unselected_fragment_count = summary
        .curve_fragments
        .checked_sub(selected_fragment_count)
        .ok_or_else(|| invalid("片段清单计数不一致。"))?;
    Ok(CadReferenceProposal {
        diagnostic: summary,
        lines,
        source_inventory,
        selected_fragment_count,
        unselected_fragment_count,
        executable: false,
        native_geometry_imported: false,
        three_dimensional_model: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad_diagnostic::CadImportReadiness;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    const REPORT: &[u8] =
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
    fn actual_named_root_and_nested_lines_no_second_scaling() {
        let p =
            select_cad_reference_lines(REPORT, &evidence(), &[key(116, 0), key(12, 0)]).unwrap();
        assert_eq!(p.lines[0].selection, key(116, 0));
        assert_eq!(p.lines[0].source_handle, "5E");
        assert_eq!(p.lines[0].occurrence_path, vec![115]);
        assert_eq!(p.lines[0].start_m, [3.6, -0.15, 0.]);
        assert_eq!(p.lines[0].end_m, [4.5, -0.15, 0.]);
        assert_eq!(p.lines[1].source_handle, "AB");
        assert!(p.lines[1].occurrence_path.is_empty());
        assert_eq!(p.lines[1].start_m, [1.4000000000000001, 0.15, 0.]);
        assert_eq!(p.lines[1].end_m, [1.4000000000000001, -0.15, 0.]);
        assert_eq!(p.diagnostic.metres_per_source_unit, 0.001);
        assert_eq!(
            p.diagnostic.import_readiness,
            CadImportReadiness::OmittedReachableRecords
        );
        assert_eq!(
            (
                p.source_inventory.len(),
                p.selected_fragment_count,
                p.unselected_fragment_count
            ),
            (278, 2, 440)
        );
        assert_eq!(
            p.source_inventory
                .iter()
                .filter(|r| r.disposition == "omitted")
                .count(),
            67
        );
        assert_eq!(
            p.source_inventory
                .iter()
                .map(|r| r.selected_fragment_indices.len())
                .sum::<usize>(),
            2
        );
        assert_eq!(
            p.source_inventory
                .iter()
                .map(|r| r.unselected_fragment_indices.len())
                .sum::<usize>(),
            440
        );
        assert!(!p.executable && !p.native_geometry_imported && !p.three_dimensional_model);
    }
    #[test]
    fn explicit_line_fragment_boundary_retained_without_semantic_inference() {
        let p = select_cad_reference_lines(REPORT, &evidence(), &[key(1, 0)]).unwrap();
        assert_eq!(p.lines[0].source_kind, "HATCH");
        assert_eq!(p.lines[0].boundary, Some([0, 3]));
        assert_eq!(p.source_inventory[0].selected_fragment_indices, vec![0]);
        assert_eq!(
            p.source_inventory[0].unselected_fragment_indices,
            vec![1, 2, 3]
        );
        assert_eq!(p.lines[0].start_m, [0., 0., 0.]);
        assert_eq!(p.lines[0].end_m, [10., 0., 0.]);
    }
    #[test]
    fn duplicate_missing_non_line_and_unbound_source_refuse() {
        for s in [
            vec![],
            vec![key(12, 0), key(12, 0)],
            vec![key(0, 0)],
            vec![key(12, 1)],
            vec![key(94, 0)],
            vec![key(202, 0)],
            vec![key(999, 0)],
        ] {
            assert!(
                select_cad_reference_lines(REPORT, &evidence(), &s).is_err(),
                "{s:?}"
            );
        }
        let mut e = evidence();
        e.source_bytes = None;
        assert!(select_cad_reference_lines(REPORT, &e, &[key(12, 0)]).is_err());
        e = evidence();
        e.report_sha256 = Some(SOURCE_SHA);
        assert!(select_cad_reference_lines(REPORT, &e, &[key(12, 0)]).is_err());
        let too_many = vec![key(12, 0); 257];
        assert!(select_cad_reference_lines(REPORT, &evidence(), &too_many).is_err());
    }
    fn modified(mutator: impl FnOnce(&mut Value)) -> Result<CadReferenceProposal> {
        let mut r: Value = serde_json::from_slice(REPORT).unwrap();
        mutator(&mut r);
        let raw = serde_json::to_vec(&r).unwrap();
        // Recomputed declared digest is test-only; demonstrates that accounting
        // and matching byte receipts still do not guarantee a valid LINE payload.
        let digest = Sha256::digest(&raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let e = CadDiagnosticEvidence {
            report_sha256: Some(&digest),
            ..evidence()
        };
        select_cad_reference_lines(&raw, &e, &[key(12, 0)])
    }
    fn chosen_fragment(r: &mut Value) -> &mut Value {
        r["report"]["curves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["source_record"] == 12 && v["segment"] == 0)
            .unwrap()
    }
    #[test]
    fn accounting_valid_but_payload_corrupt_or_unnamed_refuses() {
        assert!(modified(|r| r["report"]["source_records"][11]["handle"] = Value::Null).is_err());
        assert!(
            modified(|r| chosen_fragment(r)["curve"]["start"] = json!([1.4, 0.15, 0])).is_err()
        );
        assert!(modified(|r| chosen_fragment(r)["curve"]["start"]["extra"] = json!(true)).is_err());
        assert!(modified(|r| chosen_fragment(r)["domain"]["max"] = json!(0.5)).is_err());
        assert!(modified(|r| {
            let f = chosen_fragment(r);
            f["curve"]["end"] = f["curve"]["start"].clone();
        })
        .is_err());
    }
}
