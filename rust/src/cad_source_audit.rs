//! Bind a separate CAD source-audit report to the same raw DXF and exact
//! diagnostic. Matching declared receipts is not producer authentication or
//! import permission. Do not reinterpret annotation values as building facts.
use crate::{
    cad_diagnostic::{assess_cad_diagnostic, CadDiagnosticEvidence, CadDiagnosticResult},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
const MAX_BYTES: usize = 8 * 1024 * 1024;
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "CAD source audit bytes, provenance or occurrence links do not agree",
    )
}
fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for b in Sha256::digest(bytes).iter() {
        write!(&mut hex, "{b:02x}").expect("writing to String cannot fail");
    }
    hex
}
fn keys(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|v| v.len() == keys.len() && keys.iter().all(|k| v.contains_key(*k)))
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(bad)
}
fn val(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(bad)
}
fn count(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().ok_or_else(bad)?).map_err(|_| bad())
}
fn canon(h: &str) -> Result<String> {
    if h.is_empty() || h.len() > 16 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let n = u64::from_str_radix(h, 16).map_err(|_| bad())?;
    if n == 0 {
        return Err(bad());
    }
    Ok(format!("{n:X}"))
}

struct Record<'a> {
    kind: &'a str,
    fields: Vec<(i32, &'a str)>,
    next_line: usize,
}
fn record<'a>(lines: &[&'a str], key: &Value) -> Result<Record<'a>> {
    if !keys(key, &["handle", "line"]) {
        return Err(bad());
    }
    let line = count(&key["line"])?;
    if line == 0 || line % 2 != 1 {
        return Err(bad());
    }
    let i = line - 1;
    if lines.get(i).is_none_or(|v| v.trim() != "0") {
        return Err(bad());
    }
    let kind = lines.get(i + 1).ok_or_else(bad)?.trim();
    let mut j = i + 2;
    let mut fields = Vec::new();
    while j + 1 < lines.len() {
        let code = lines[j].trim().parse::<i32>().map_err(|_| bad())?;
        if code == 0 {
            break;
        }
        if code != 999 {
            fields.push((code, lines[j + 1]));
        }
        j += 2;
    }
    let r = Record {
        kind,
        fields,
        next_line: j + 1,
    };
    let handle = r.one(5)?.ok_or_else(bad)?;
    if canon(handle.trim())? != val(&key["handle"])? {
        return Err(bad());
    }
    Ok(r)
}
impl<'a> Record<'a> {
    fn one(&self, code: i32) -> Result<Option<&'a str>> {
        let mut depth = 0usize;
        let mut value = None;
        for &(k, v) in &self.fields {
            if k == 102 {
                if v.trim().starts_with('{') {
                    depth += 1;
                } else if v.trim() == "}" && depth > 0 {
                    depth -= 1;
                } else {
                    return Err(bad());
                }
                continue;
            }
            if depth == 0 && k == code {
                if value.replace(v).is_some() {
                    return Err(bad());
                }
            }
        }
        if depth != 0 {
            return Err(bad());
        }
        Ok(value)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CadSourceAuditBinding {
    pub source_sha256: String,
    pub exact_report_sha256: String,
    pub source_audit_sha256: String,
    pub attributed_root_inserts: usize,
    pub reachable_annotations: usize,
    pub exact_omitted: usize,
    pub exact_curves: usize,
    pub import_authorized: bool,
}
pub fn bind_cad_source_audit(
    source: &[u8],
    exact: &[u8],
    audit: &[u8],
    source_sha: &str,
    exact_sha: &str,
    audit_sha: &str,
) -> Result<CadSourceAuditBinding> {
    if source.is_empty()
        || source.len() > 2 * 1024 * 1024
        || exact.len() > MAX_BYTES
        || audit.len() > MAX_BYTES
    {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "source audit byte budget",
        ));
    }
    if digest(source) != source_sha || digest(exact) != exact_sha || digest(audit) != audit_sha {
        return Err(bad());
    }
    let CadDiagnosticResult::Report { summary } = assess_cad_diagnostic(
        exact,
        Some(&CadDiagnosticEvidence {
            source_sha256: Some(source_sha),
            report_sha256: Some(exact_sha),
            source_bytes: Some(source),
        }),
    )?
    else {
        return Err(bad());
    };
    let ex = strict_json_bounded(exact, MAX_BYTES).map_err(|_| bad())?;
    let v = strict_json_bounded(audit, MAX_BYTES).map_err(|_| bad())?;
    if !keys(
        &v,
        &[
            "schema",
            "source_bytes",
            "source_insunits",
            "resolved_units",
            "metres_per_source_unit",
            "exact_profile_complete",
            "exact_omitted",
            "attributed_root_inserts",
            "other_model_seqend_count",
            "reachable_model_annotations",
            "coverage",
        ],
    ) || v["schema"] != "tomo.dxf.source-audit/1"
        || v["coverage"]
            != "root_model_attributed_inserts_and_annotations_reached_by_exact_v1_traversal_only"
        || count(&v["source_bytes"])? != source.len()
        || v["source_insunits"] != ex["report"]["source_insunits"]
        || v["resolved_units"] != summary.resolved_units
        || v["metres_per_source_unit"].as_f64() != Some(summary.metres_per_source_unit)
        || count(&v["exact_omitted"])? != summary.omitted_records
        || v["exact_profile_complete"].as_bool() != Some(summary.all_reachable_admitted)
    {
        return Err(bad());
    }
    count(&v["other_model_seqend_count"])?;
    let text = std::str::from_utf8(source).map_err(|_| bad())?;
    let lines: Vec<_> = text.lines().collect();
    let inserts = rows(&v["attributed_root_inserts"])?;
    let annotations = rows(&v["reachable_model_annotations"])?;
    if inserts.len() > 512 || annotations.len() > 512 {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    for insert in inserts {
        if !keys(
            insert,
            &[
                "source",
                "block_name",
                "layer",
                "raw_owner",
                "attributes",
                "seqend",
            ],
        ) {
            return Err(bad());
        }
        let root = record(&lines, &insert["source"])?;
        if root.kind != "INSERT"
            || root.one(66)?.map(str::trim) != Some("1")
            || !seen.insert(count(&insert["source"]["line"])?)
        {
            return Err(bad());
        }
        let mut next = root.next_line;
        let attrs = rows(&insert["attributes"])?;
        if attrs.is_empty() || attrs.len() > 64 {
            return Err(bad());
        }
        for attr in attrs {
            if !keys(attr, &["source", "layer", "tag", "raw_value", "raw_owner"])
                || count(&attr["source"]["line"])? != next
            {
                return Err(bad());
            }
            let r = record(&lines, &attr["source"])?;
            if r.kind != "ATTRIB" || r.one(1)? != Some(val(&attr["raw_value"])?) {
                return Err(bad());
            }
            next = r.next_line;
        }
        if count(&insert["seqend"]["line"])? != next
            || record(&lines, &insert["seqend"])?.kind != "SEQEND"
        {
            return Err(bad());
        }
    }
    let exact_rows = rows(&ex["report"]["source_records"])?;
    let mut ord_seen = BTreeSet::new();
    for row in annotations {
        if !keys(
            row,
            &[
                "source",
                "occurrence_path",
                "exact_ordinal",
                "effective_layer",
                "annotation",
            ],
        ) {
            return Err(bad());
        }
        let ordinal = count(&row["exact_ordinal"])?;
        if !ord_seen.insert(ordinal) {
            return Err(bad());
        }
        let er = ordinal
            .checked_sub(1)
            .and_then(|i| exact_rows.get(i))
            .ok_or_else(bad)?;
        let r = record(&lines, &row["source"])?;
        if !matches!(r.kind, "TEXT" | "MTEXT" | "DIMENSION" | "LEADER")
            || er["kind"] != r.kind
            || er["line"] != row["source"]["line"]
            || canon(val(&er["handle"])?)? != val(&row["source"]["handle"])?
            || er["layer"] != row["effective_layer"]
        {
            return Err(bad());
        }
        let path = rows(&row["occurrence_path"])?;
        let ordinals = rows(&er["occurrence_path"])?;
        if path.len() != ordinals.len() {
            return Err(bad());
        }
        for (key, ord) in path.iter().zip(ordinals) {
            let orig = count(ord)?
                .checked_sub(1)
                .and_then(|i| exact_rows.get(i))
                .ok_or_else(bad)?;
            if record(&lines, key)?.kind != "INSERT"
                || orig["line"] != key["line"]
                || canon(val(&orig["handle"])?)? != val(&key["handle"])?
            {
                return Err(bad());
            }
        }
        let fields: Value = serde_json::to_value(&r.fields).map_err(|_| bad())?;
        if row["annotation"]["fields"] != fields {
            return Err(bad());
        }
    }
    Ok(CadSourceAuditBinding {
        source_sha256: source_sha.into(),
        exact_report_sha256: exact_sha.into(),
        source_audit_sha256: audit_sha.into(),
        attributed_root_inserts: inserts.len(),
        reachable_annotations: annotations.len(),
        exact_omitted: summary.omitted_records,
        exact_curves: summary.curve_fragments,
        import_authorized: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    const EXACT: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const AUDIT: &[u8] =
        include_bytes!("../../benchmarks/results/hst4-dxf-source-audit/source-audit.json");
    const S: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
    const E: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
    const A: &str = "7a5a5c6528a66ef078140b47f242bac2c1de571a786ba8edcae526e0a22d28ce";
    #[test]
    fn actual_source_two_reports_bound_without_native_import() {
        let r = bind_cad_source_audit(SOURCE, EXACT, AUDIT, S, E, A).unwrap();
        assert_eq!(
            (
                r.attributed_root_inserts,
                r.reachable_annotations,
                r.exact_curves,
                r.exact_omitted
            ),
            (15, 21, 442, 67)
        );
        assert!(!r.import_authorized);
    }
    #[test]
    fn changed_byte_and_forged_occurrence_refuse_even_with_rehashed_report() {
        let mut bad = SOURCE.to_vec();
        bad[5] ^= 1;
        assert!(bind_cad_source_audit(&bad, EXACT, AUDIT, S, E, A).is_err());
        let mut v: Value = serde_json::from_slice(AUDIT).unwrap();
        v["reachable_model_annotations"][0]["source"]["line"] = serde_json::json!(200);
        let bad = serde_json::to_vec(&v).unwrap();
        assert!(bind_cad_source_audit(SOURCE, EXACT, &bad, S, E, &digest(&bad)).is_err());
    }
}
