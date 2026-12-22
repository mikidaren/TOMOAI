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
use std::collections::{BTreeMap, BTreeSet};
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
fn physical_record<'a>(lines: &[&'a str], line: usize) -> Result<Record<'a>> {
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
    Ok(Record {
        kind,
        fields,
        next_line: j + 1,
    })
}
fn record<'a>(lines: &[&'a str], key: &Value) -> Result<Record<'a>> {
    if !keys(key, &["handle", "line"]) {
        return Err(bad());
    }
    let r = physical_record(lines, count(&key["line"])?)?;
    if canon(r.one(5)?.ok_or_else(bad)?.trim())? != val(&key["handle"])? {
        return Err(bad());
    }
    Ok(r)
}
fn model_scope(r: &Record<'_>) -> Result<bool> {
    let paper = r.one(67)?.map(str::trim).unwrap_or("0");
    if !matches!(paper, "0" | "1") {
        return Err(bad());
    }
    Ok(paper == "0"
        && !r
            .one(410)?
            .is_some_and(|x| !x.trim().eq_ignore_ascii_case("Model")))
}
/// Scan physical ENTITIES roots independently of any caller-reported
/// diagnostic row counts. Does not descend arbitrary INSERT definitions.
fn expected_root_inserts(lines: &[&str]) -> Result<BTreeSet<usize>> {
    let mut roots = BTreeSet::new();
    let mut in_entities = false;
    let mut j = 0usize;
    while j + 1 < lines.len() {
        let code = lines[j].trim().parse::<i32>().map_err(|_| bad())?;
        if code == 0 {
            let kind = lines[j + 1].trim();
            if kind == "SECTION" {
                in_entities = lines.get(j + 2).is_some_and(|s| s.trim() == "2")
                    && lines.get(j + 3).is_some_and(|s| s.trim() == "ENTITIES");
            } else if kind == "ENDSEC" {
                in_entities = false;
            } else if in_entities && kind == "INSERT" {
                let row = physical_record(lines, j + 1)?;
                if model_scope(&row)? && row.one(66)?.map(str::trim) == Some("1") {
                    roots.insert(j + 1);
                }
            }
        }
        j += 2;
    }
    Ok(roots)
}
fn owner_matches(r: &Record<'_>, v: &Value) -> Result<bool> {
    match r.one(330)? {
        None => Ok(v.is_null()),
        Some(raw) => Ok(v.as_str() == Some(canon(raw.trim())?.as_str())),
    }
}
/// Strict plain-name carrier. Escaped names require native decoded-name
/// evidence before being admitted here.
fn name_matches(r: &Record<'_>, code: i32, v: &Value, default: Option<&str>) -> Result<bool> {
    let name = r.one(code)?.map(str::trim).or(default).ok_or_else(bad)?;
    Ok(!name.contains(r"\U+") && v.as_str() == Some(name))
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
/// Independently bind exact-report occurrence rows to actual physical DXF
/// declarations. This only checks identity, block ancestry, and effective
/// layer; never re-derives native projected geometry or licensing permission.
struct RawOccurrence<'a> {
    record: Record<'a>,
    block: Option<&'a str>,
    model_root: bool,
}
pub(crate) struct RawOccurrenceIndex<'a> {
    by_line: BTreeMap<usize, RawOccurrence<'a>>,
    blocks: BTreeMap<String, BTreeSet<usize>>,
}
fn plain_name(s: &str) -> Result<&str> {
    let s = s.trim();
    if s.is_empty() || s.contains(r"\U+") {
        return Err(bad());
    }
    Ok(s)
}
impl<'a> RawOccurrenceIndex<'a> {
    pub(crate) fn read(source: &'a [u8]) -> Result<Self> {
        if source.is_empty() || source.len() > 2 * 1024 * 1024 {
            return Err(bad());
        }
        let text = std::str::from_utf8(source).map_err(|_| bad())?;
        let lines: Vec<_> = text.lines().collect();
        if lines.len() % 2 != 0 {
            return Err(bad());
        }
        let mut index = Self {
            by_line: BTreeMap::new(),
            blocks: BTreeMap::new(),
        };
        let mut section = "";
        let mut block = None;
        let mut j = 0usize;
        while j + 1 < lines.len() {
            let code = lines[j].trim().parse::<i32>().map_err(|_| bad())?;
            if code != 0 {
                j += 2;
                continue;
            }
            let line = j + 1;
            let record = physical_record(&lines, line)?;
            let next = record.next_line.checked_sub(1).ok_or_else(bad)?;
            if next <= j {
                return Err(bad());
            }
            match record.kind {
                "SECTION" => {
                    if !section.is_empty() || block.is_some() {
                        return Err(bad());
                    }
                    // HEADER's variables can contain additional group 2
                    // strings before the next group 0, so use the actual
                    // leading SECTION declaration rather than a generic row.
                    if lines.get(j + 2).is_none_or(|v| v.trim() != "2") {
                        return Err(bad());
                    }
                    section = plain_name(lines.get(j + 3).ok_or_else(bad)?)?;
                }
                "ENDSEC" => {
                    if block.is_some() || section.is_empty() {
                        return Err(bad());
                    }
                    section = "";
                }
                "BLOCK" if section == "BLOCKS" => {
                    if block.is_some() {
                        return Err(bad());
                    }
                    let name = plain_name(record.one(2)?.ok_or_else(bad)?)?;
                    if index
                        .blocks
                        .insert(name.to_ascii_uppercase(), BTreeSet::new())
                        .is_some()
                    {
                        return Err(bad());
                    }
                    block = Some(name);
                }
                "ENDBLK" if section == "BLOCKS" => {
                    if block.take().is_none() {
                        return Err(bad());
                    }
                }
                _ if section == "ENTITIES" || section == "BLOCKS" => {
                    if section == "BLOCKS" {
                        let name = block.ok_or_else(bad)?;
                        index
                            .blocks
                            .get_mut(&name.to_ascii_uppercase())
                            .ok_or_else(bad)?
                            .insert(line);
                    }
                    let model_root = section == "ENTITIES" && model_scope(&record)?;
                    if index
                        .by_line
                        .insert(
                            line,
                            RawOccurrence {
                                record,
                                block,
                                model_root,
                            },
                        )
                        .is_some()
                    {
                        return Err(bad());
                    }
                }
                _ => {}
            }
            j = next;
        }
        if !section.is_empty() || block.is_some() {
            return Err(bad());
        }
        Ok(index)
    }
    fn row(&self, line: usize, kind: &str, handle: &Value) -> Result<&RawOccurrence<'a>> {
        let raw = self.by_line.get(&line).ok_or_else(bad)?;
        if raw.record.kind != kind {
            return Err(bad());
        }
        match raw.record.one(5)? {
            Some(h) if handle.as_str() == Some(canon(h.trim())?.as_str()) => {}
            None if handle.is_null() => {}
            _ => return Err(bad()),
        }
        Ok(raw)
    }
    pub(crate) fn verify_occurrence(&self, source: &Value, rows: &[Value]) -> Result<()> {
        let path = source["occurrence_path"].as_array().ok_or_else(bad)?;
        if path.len() > 64 {
            return Err(bad());
        }
        let mut expected_block: Option<&str> = None;
        let mut inherited_layer = "0";
        let mut visited = BTreeSet::new();
        for (i, value) in path
            .iter()
            .chain(std::iter::once(&source["ordinal"]))
            .enumerate()
        {
            let ordinal = count(value)?;
            let r = rows
                .get(ordinal.checked_sub(1).ok_or_else(bad)?)
                .ok_or_else(bad)?;
            if count(&r["ordinal"])? != ordinal {
                return Err(bad());
            }
            let raw = self.row(count(&r["line"])?, val(&r["kind"])?, &r["handle"])?;
            if i == 0 {
                if !raw.model_root || raw.block.is_some() {
                    return Err(bad());
                }
            } else if !raw
                .block
                .zip(expected_block)
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                || raw.model_root
                || !model_scope(&raw.record)?
            {
                return Err(bad());
            }
            let authored = plain_name(raw.record.one(8)?.unwrap_or("0"))?;
            let effective = if authored == "0" {
                inherited_layer
            } else {
                authored
            };
            if val(&r["layer"])? != effective {
                return Err(bad());
            }
            if i < path.len() {
                if raw.record.kind != "INSERT" || r["disposition"] != "expanded" {
                    return Err(bad());
                }
                let target = plain_name(raw.record.one(2)?.ok_or_else(bad)?)?;
                if !self.blocks.contains_key(&target.to_ascii_uppercase())
                    || !visited.insert(target.to_ascii_uppercase())
                {
                    return Err(bad());
                }
                expected_block = Some(target);
                inherited_layer = effective;
            }
        }
        Ok(())
    }
    /// Exact physical declaration coverage for each explicitly reported
    /// excluded block, not verification that the exclusion list is complete.
    pub(crate) fn verify_excluded(&self, block: &str, decls: &[Value]) -> Result<()> {
        let expected = self
            .blocks
            .get(&block.to_ascii_uppercase())
            .ok_or_else(bad)?;
        let mut seen = BTreeSet::new();
        for d in decls {
            let line = count(&d["line"])?;
            let row = self.row(line, val(&d["kind"])?, &d["handle"])?;
            if !row
                .block
                .is_some_and(|name| name.eq_ignore_ascii_case(block))
                || !seen.insert(line)
            {
                return Err(bad());
            }
        }
        if &seen != expected {
            return Err(bad());
        }
        Ok(())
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
    pub typed_annotation_semantics_verified: bool,
    pub scope: &'static str,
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
            || !model_scope(&root)?
            || !name_matches(&root, 2, &insert["block_name"], None)?
            || !name_matches(&root, 8, &insert["layer"], Some("0"))?
            || !owner_matches(&root, &insert["raw_owner"])?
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
            if r.kind != "ATTRIB"
                || !model_scope(&r)?
                || r.one(1)? != Some(val(&attr["raw_value"])?)
                || !name_matches(&r, 2, &attr["tag"], None)?
                || !name_matches(&r, 8, &attr["layer"], Some("0"))?
                || !owner_matches(&r, &attr["raw_owner"])?
            {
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
    if seen != expected_root_inserts(&lines)? {
        return Err(bad());
    }
    let exact_rows = rows(&ex["report"]["source_records"])?;
    let mut expected_annotations = BTreeSet::new();
    for er in exact_rows {
        if matches!(
            er["kind"].as_str(),
            Some("TEXT" | "MTEXT" | "DIMENSION" | "LEADER")
        ) {
            let raw = physical_record(&lines, count(&er["line"])?)?;
            if raw.kind != val(&er["kind"])? {
                return Err(bad());
            }
            if model_scope(&raw)? {
                expected_annotations.insert(count(&er["ordinal"])?);
            }
        }
    }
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
    if ord_seen != expected_annotations {
        return Err(bad());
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
        typed_annotation_semantics_verified: false,
        scope: "raw_root_insert_coverage_and_exact_traversal_annotation_coverage_only",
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
    #[test]
    fn empty_or_forged_complete_source_audit_has_no_coverage() {
        let mut v: Value = serde_json::from_slice(AUDIT).unwrap();
        v["attributed_root_inserts"] = serde_json::json!([]);
        v["reachable_model_annotations"] = serde_json::json!([]);
        let bad = serde_json::to_vec(&v).unwrap();
        assert!(bind_cad_source_audit(SOURCE, EXACT, &bad, S, E, &digest(&bad)).is_err());
        let mut v: Value = serde_json::from_slice(AUDIT).unwrap();
        v["attributed_root_inserts"][0]["block_name"] = serde_json::json!("WRONG");
        let bad = serde_json::to_vec(&v).unwrap();
        assert!(bind_cad_source_audit(SOURCE, EXACT, &bad, S, E, &digest(&bad)).is_err());
        let mut v: Value = serde_json::from_slice(AUDIT).unwrap();
        v["attributed_root_inserts"][0]["attributes"][0]["tag"] = serde_json::json!("WRONG");
        let bad = serde_json::to_vec(&v).unwrap();
        assert!(bind_cad_source_audit(SOURCE, EXACT, &bad, S, E, &digest(&bad)).is_err());
    }
}
