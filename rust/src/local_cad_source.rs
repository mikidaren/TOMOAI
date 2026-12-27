//! Local drawing input budgets, separate from provider wire, native checkpoint
//! and report limits. Source bytes stay with the owning host.
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use std::{fs, path::Path};

/// Matches the native source-specific DWG inspection/projection admission limit.
pub const MAX_LOCAL_DWG_SOURCE_BYTES: u64 = 64 * 1024 * 1024;
/// Native paginated read-only DXF inspection, not reviewed editable import.
pub const MAX_LOCAL_DXF_PAGED_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
/// Existing unpaged/reviewed edit route remains on its carrier's smaller cap.
pub const MAX_LOCAL_DXF_EDIT_SOURCE_BYTES: u64 = 8 * 1024 * 1024;

/// Stream an explicitly owner-selected local drawing pin. This is a source
/// budget, not a grant to send the original drawing to a model.
pub(crate) fn digest_local_drawing_source(path: &Path, limit: u64) -> Result<String> {
    let m = fs::metadata(path)
        .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "local drawing source unavailable"))?;
    if !path.is_absolute() || !m.is_file() || m.len() == 0 {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "nonempty regular absolute local drawing required",
        ));
    }
    if m.len() > limit {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            format!(
                "local drawing {} bytes exceeds current source carrier budget {limit} bytes",
                m.len()
            ),
        ));
    }
    digest_file(path, limit)
}

/// A read-only, bounded native DXF page. Source-record and curve offsets are
/// intentionally independent; a curve may refer to a record on another page.
/// This is not the reviewed editable-import route.
pub fn inspect_local_dxf_source_page(
    drawing: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    explicit_units: Option<&str>,
    record_offset: u64,
    curve_offset: u64,
    limit: usize,
    out: &Path,
) -> Result<serde_json::Value> {
    use serde_json::{json, Value};
    use std::{
        ffi::{OsStr, OsString},
        fs::OpenOptions,
        io::Write,
    };
    let bad = |s: &str| Fault::new(ErrorCode::InvalidIntent, s);
    let units = explicit_units.unwrap_or("declared");
    if !out.is_absolute()
        || !native.is_absolute()
        || !(1..=256).contains(&limit)
        || !matches!(units, "declared" | "mm" | "cm" | "m" | "in" | "ft")
    {
        return Err(bad(
            "pinned native DXF page, supported units, and fresh output required",
        ));
    }
    let check = || -> Result<()> {
        if digest_local_drawing_source(drawing, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES)? != source_sha
            || digest_file(native, 256 * 1024 * 1024)? != native_sha
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "DXF source or native carrier pin differs",
            ));
        }
        Ok(())
    };
    check()?;
    fs::create_dir(out).map_err(|_| bad("new isolated DXF page output required"))?;
    let args: Vec<OsString> = vec![
        "kernel".into(),
        "dxf-inspect-exact".into(),
        drawing.as_os_str().into(),
        "--units".into(),
        units.into(),
        "--record-offset".into(),
        record_offset.to_string().into(),
        "--curve-offset".into(),
        curve_offset.to_string().into(),
        "--limit".into(),
        limit.to_string().into(),
    ];
    let refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    // The raw source can be large while each actual derived page stays bounded.
    let raw = crate::agent_cad_binding::native_stdout(native, out, &refs, 8 * 1024 * 1024)?;
    let v = crate::request::strict_json_bounded(&raw, 8 * 1024 * 1024)
        .map_err(|_| bad("native DXF page receipt invalid"))?;
    if v["schema"] != "tomo.dxf-exact-inspection-page/1"
        || v["inspection_only"] != true
        || v["profile"] != "exact_curve_geometry"
        || !v["whole_report_returned"].is_boolean()
    {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "native carrier did not return paginated DXF inspection",
        ));
    }
    for (field, rows, offset) in [
        ("source_record_page", "source_records", record_offset),
        ("curve_page", "curves", curve_offset),
    ] {
        let p = &v[field];
        let n = v["report"][rows]
            .as_array()
            .ok_or_else(|| bad("native DXF page rows missing"))?
            .len();
        let eligible = p["eligible"]
            .as_u64()
            .ok_or_else(|| bad("native DXF page total missing"))?;
        let next = offset
            .checked_add(n as u64)
            .ok_or_else(|| bad("DXF page offset overflow"))?;
        if p["offset"] != offset
            || p["limit"] != limit
            || p["returned"] != n
            || n > limit
            || offset > eligible
            || next > eligible
            || p["next_offset"] != json!((next < eligible).then_some(next))
        {
            return Err(bad("native DXF page pagination differs"));
        }
    }
    check()?;
    let publish = |name: &str, bytes: &[u8]| -> Result<()> {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(out.join(name))
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|_| bad("cannot retain DXF page receipt"))
    };
    publish("native-receipt.json", &raw)?;
    let result = json!({"schema":"tomoai.local-dxf-source-page/1",
        "source_sha256":source_sha,"native_sha256":native_sha,"source_bytes":fs::metadata(drawing).map_err(|_|bad("source metadata"))?.len(),
        "native_receipt_sha256":crate::agent_loop::hash(&raw),"native_receipt_path":"native-receipt.json",
        "source_record_page":v["source_record_page"],"curve_page":v["curve_page"],"report":v["report"],
        "whole_report_returned":v["whole_report_returned"],"source_only":true,"source_unchanged":true,
        "measurement_verified":false,"provider_calls":0,"geometry_written":false});
    publish(
        "source-page.json",
        &serde_json::to_vec(&result).map_err(|_| bad("DXF page result encoding"))?,
    )?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual >8 MiB generic DXF and pinned native paged carrier"]
    fn actual_large_dxf_two_native_source_pages() {
        let source = std::path::PathBuf::from(std::env::var_os("TOMOAI_LARGE_DXF_SOURCE").unwrap());
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_LARGE_CAD_NATIVE").unwrap());
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_LARGE_DXF_OUT").unwrap());
        let source_pin = std::env::var("TOMOAI_LARGE_DXF_SHA256").unwrap();
        let native_pin = std::env::var("TOMOAI_LARGE_CAD_NATIVE_SHA256").unwrap();
        assert!(fs::metadata(&source).unwrap().len() > MAX_LOCAL_DXF_EDIT_SOURCE_BYTES);
        assert!(digest_file(&source, MAX_LOCAL_DXF_EDIT_SOURCE_BYTES).is_err());
        fs::create_dir(&out).unwrap();
        let a = inspect_local_dxf_source_page(
            &source,
            &source_pin,
            &native,
            &native_pin,
            None,
            0,
            0,
            64,
            &out.join("page-000"),
        )
        .unwrap();
        let b = inspect_local_dxf_source_page(
            &source,
            &source_pin,
            &native,
            &native_pin,
            None,
            64,
            64,
            64,
            &out.join("page-064"),
        )
        .unwrap();
        for (r, next) in [(&a, 64), (&b, 128)] {
            assert_eq!(r["source_record_page"]["returned"], 64);
            assert_eq!(r["curve_page"]["returned"], 64);
            assert_eq!(r["source_record_page"]["next_offset"], next);
            assert_eq!(r["curve_page"]["next_offset"], next);
            assert_eq!(r["whole_report_returned"], false);
            assert_eq!(r["geometry_written"], false);
            assert_eq!(r["provider_calls"], 0);
            let recs = r["report"]["source_records"].as_array().unwrap();
            let curves = r["report"]["curves"].as_array().unwrap();
            // This generic LINE-only fixture has one actual curve per record;
            // the public API keeps offsets independent for general DXF.
            assert!(recs
                .iter()
                .zip(curves)
                .all(|(rec, curve)| rec["ordinal"] == curve["source_record"]));
        }
        let ids = |v: &serde_json::Value| {
            v["report"]["source_records"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["ordinal"].as_u64().unwrap())
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert!(ids(&a).is_disjoint(&ids(&b)));
        assert_eq!(
            digest_local_drawing_source(&source, MAX_LOCAL_DXF_PAGED_SOURCE_BYTES).unwrap(),
            source_pin
        );
    }
}
