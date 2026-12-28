//! Additional native-authored block names/labels. No local DXF parser.
use super::{bad, categories, save, Request};
use crate::{
    local_cad_source::{digest_local_drawing_source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES},
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    time::{Duration, Instant},
};

pub(super) fn acquire(req: &Request, start: Instant) -> Result<Value> {
    let mut rows = Vec::new();
    let mut pages = Vec::new();
    let mut offset = 0;
    let mut fault = None;
    let mut complete = false;
    let units = req.unit_assumption.as_deref().unwrap_or("declared");
    loop {
        if start.elapsed() >= Duration::from_secs(req.time_budget_seconds) {
            break;
        }
        let dir = req.out.join(format!("labels-{:05}", pages.len() + 1));
        fs::create_dir(&dir).map_err(|_| bad("fresh label page output required"))?;
        let args: Vec<OsString> = vec![
            "kernel".into(),
            "dxf-label-locators".into(),
            req.drawing.as_os_str().into(),
            "--units".into(),
            units.into(),
            "--offset".into(),
            offset.to_string().into(),
            "--limit".into(),
            "256".into(),
        ];
        let refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        let raw = match crate::agent_cad_binding::native_stdout(
            &req.native,
            &dir,
            &refs,
            8 * 1024 * 1024,
        ) {
            Ok(raw) => raw,
            Err(e) => {
                fault = Some(e);
                break;
            }
        };
        let v = crate::request::strict_json_bounded(&raw, 8 * 1024 * 1024)
            .map_err(|_| bad("native label page JSON invalid"))?;
        let r = v["rows"]
            .as_array()
            .ok_or_else(|| bad("native label rows absent"))?;
        let eligible = v["eligible"]
            .as_u64()
            .ok_or_else(|| bad("native labels eligible absent"))?;
        let next = offset + r.len() as u64;
        if v["schema"] != "tomo.dxf-label-locators/1"
            || v["page_offset"] != offset
            || v["page_limit"] != 256
            || next > eligible
            || v["next_offset"] != json!((next < eligible).then_some(next))
            || r.len() > 256
        {
            return Err(bad("native label paging differs"));
        }
        let pin = crate::agent_loop::hash(&raw);
        fs::write(dir.join("native-receipt.json"), &raw)
            .map_err(|_| bad("retain exact label page"))?;
        for row in r {
            rows.push(json!({"native_label_receipt_sha256":pin,"native_row":row}));
        }
        pages.push(json!({"native_label_receipt_sha256":pin,"page_result_leaf":format!("labels-{:05}/native-receipt.json",pages.len()+1),"page_offset":offset,"eligible":eligible,"next_offset":v["next_offset"],"omitted_or_unexpanded_branches":v["omitted_or_unexpanded_branches"]}));
        if next == eligible {
            complete = true;
            break;
        }
        offset = next;
    }
    if digest_local_drawing_source(&req.drawing, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)?
        != req.source_sha256
        || crate::reference_runner::digest_file(&req.native, 256 * 1024 * 1024)?
            != req.native_sha256
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "native label source or carrier changed",
        ));
    }
    let result = json!({"schema":"tomoai.dxf-native-label-evidence/1","source_sha256":req.source_sha256,"native_sha256":req.native_sha256,"pages":pages,"all_label_pages_read":complete,"labels":rows,"fault":fault,"measurement_verified":false,"geometry_written":false});
    save(&req.out.join("native-label-evidence.json"), &result)?;
    Ok(result)
}
fn handle_path(record: &Value, records: &BTreeMap<u64, (Value, String)>) -> Option<Vec<String>> {
    record["occurrence_path"]
        .as_array()?
        .iter()
        .map(|i| {
            records.get(&i.as_u64()?)?.0["handle"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}
/// Cold-read all native label pages already prepared in one parse.
pub(super) fn from_prepared(
    req: &Request,
    prepared: &crate::dxf_prepared_pages::PreparedDxfPages,
) -> Result<Value> {
    let mut rows = Vec::new();
    let mut pages = Vec::new();
    let mut offset = 0u64;
    for item in prepared.label_pages()? {
        let (index, page) = item?;
        let r = page["rows"]
            .as_array()
            .ok_or_else(|| bad("prepared label rows absent"))?;
        let eligible = page["eligible"]
            .as_u64()
            .ok_or_else(|| bad("prepared labels eligible absent"))?;
        let next = offset + r.len() as u64;
        if page["schema"] != "tomo.dxf-label-locators/1"
            || index["offset"] != offset
            || page["page_offset"] != offset
            || next > eligible
            || page["next_offset"] != json!((next < eligible).then_some(next))
        {
            return Err(bad("prepared label page sequence differs"));
        }
        for row in r {
            rows.push(json!({"native_label_receipt_sha256":index["sha256"],"native_row":row}));
        }
        pages.push(json!({"native_label_receipt_sha256":index["sha256"],"prepared_relative_path":index["relative_path"],"page_offset":offset,"eligible":eligible,"next_offset":page["next_offset"]}));
        offset = next;
    }
    if prepared.index["label_count"] != offset {
        return Err(bad("prepared label coverage differs"));
    }
    let result = json!({"schema":"tomoai.dxf-native-label-evidence/1","source_sha256":req.source_sha256,"native_sha256":req.native_sha256,"pages":pages,"all_label_pages_read":true,"labels":rows,"measurement_verified":false,"geometry_written":false});
    save(&req.out.join("native-label-evidence.json"), &result)?;
    Ok(result)
}
pub(super) struct BlockLookup<'a> {
    by_path: BTreeMap<Vec<String>, Option<&'a Value>>,
}
impl<'a> BlockLookup<'a> {
    pub(super) fn new(labels: &'a Value) -> Self {
        let mut by_path = BTreeMap::new();
        for l in labels["labels"].as_array().into_iter().flatten() {
            let row = &l["native_row"];
            if row["kind"] != "INSERT" {
                continue;
            }
            let Some(handle) = row["source"]["handle"].as_str() else {
                continue;
            };
            let Some(mut path) = row["occurrence_path"].as_array().and_then(|a| {
                a.iter()
                    .map(|v| v["handle"].as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            }) else {
                continue;
            };
            path.push(handle.into());
            by_path
                .entry(path)
                .and_modify(|v| *v = None)
                .or_insert(Some(l));
        }
        Self { by_path }
    }
    pub(super) fn block_role_evidence(
        &self,
        record: &Value,
        records: &BTreeMap<u64, (Value, String)>,
    ) -> Vec<(&'static str, Value)> {
        let Some(path) = handle_path(record, records) else {
            return vec![];
        };
        let mut hits = Vec::new();
        for i in 1..=path.len() {
            let Some(Some(actual)) = self.by_path.get(&path[..i]) else {
                continue;
            };
            let row = &actual["native_row"];
            if row["expansion_state"] != "ordinary_insert_occurrence_expanded" {
                continue;
            }
            let Some(name) = row["block_name"].as_str() else {
                continue;
            };
            for class in categories(name) {
                hits.push((class,json!({"basis":"actual_native_insert_block_name","block_name":name,"source":row["source"],"occurrence_path":row["occurrence_path"],"native_label_receipt_sha256":actual["native_label_receipt_sha256"],"categories":[class]})));
            }
        }
        hits
    }
}
