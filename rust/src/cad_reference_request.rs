//! Bounded read-only transport for explicit CAD diagnostic reference lines.
//! The input contains exact caller-supplied bytes encoded as canonical
//! lowercase hex, expected source/report SHA-256 digests, and explicit
//! fragment keys. No file path, URL, host identity, command, or authority.
//! A result retains *all* source inventory and is not an import or model.
use crate::{
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::{select_cad_reference_lines, CadReferenceProposal, CadReferenceSelection},
    request::MAX_INPUT_BYTES,
    types::{ErrorCode, Fault, Result, MAX_SAFE_INTEGER},
};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{json, Value};
use std::{fmt, marker::PhantomData};

/// Dedicated CLI stdin ceiling. Do not enlarge all existing JSON/MCP tools.
pub const MAX_CAD_REFERENCE_REQUEST_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_CAD_REFERENCE_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_SOURCE_BYTES: usize = 256 * 1024;
const MAX_REPORT_BYTES: usize = 512 * 1024;
const MAX_SELECTIONS: usize = 256;
/// Preserve the existing 64KiB MCP frame including JSON-RPC envelope.
const MCP_ARGUMENT_BYTES: usize = MAX_INPUT_BYTES - 1024;
const MCP_RESPONSE_QUOTED_BYTES: usize = MAX_INPUT_BYTES - 1024;

struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named CAD reference request record")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(m)).map(Named)
            }
        }
        d.deserialize_map(V(PhantomData))
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    source_hex: String,
    report_hex: String,
    source_sha256: String,
    report_sha256: String,
    selections: Vec<Named<CadReferenceSelection>>,
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
/// Byte-preserving, bounded canonical hex; no UTF-8 interpretation,
/// whitespace normalization, reserialization of reports or implicit padding.
fn decode(s: &str, max: usize) -> Result<Vec<u8>> {
    if s.len() > 2 * max {
        return Err(limit("CAD引用原始字节超过传输预算。"));
    }
    if s.is_empty() || s.len() % 2 != 0 {
        return Err(invalid("CAD引用字节须为非空偶数长度的小写hex。"));
    }
    s.as_bytes()
        .chunks_exact(2)
        .map(|p| {
            let a = nibble(p[0]).ok_or_else(|| invalid("CAD引用字节须为规范小写hex。"))?;
            let b = nibble(p[1]).ok_or_else(|| invalid("CAD引用字节须为规范小写hex。"))?;
            Ok((a << 4) | b)
        })
        .collect()
}
fn canonical_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| nibble(b).is_some())
}
fn decode_request(req: &Request) -> Result<(Vec<u8>, Vec<u8>, Vec<CadReferenceSelection>)> {
    if !canonical_digest(&req.source_sha256) || !canonical_digest(&req.report_sha256) {
        return Err(invalid("必须显式提供两条规范小写SHA-256。"));
    }
    if !(1..=MAX_SELECTIONS).contains(&req.selections.len()) {
        return Err(limit("参考线明示选择须为1至256个片段。"));
    }
    let keys: Vec<_> = req.selections.iter().map(|k| k.0).collect();
    if keys.iter().any(|k| {
        k.source_ordinal == 0
            || k.source_ordinal as u128 > MAX_SAFE_INTEGER as u128
            || k.fragment_index as u128 > MAX_SAFE_INTEGER as u128
    }) {
        return Err(invalid("参考片段来源序号或索引无效。"));
    }
    let source = decode(&req.source_hex, MAX_SOURCE_BYTES)?;
    let report = decode(&req.report_hex, MAX_REPORT_BYTES)?;
    Ok((source, report, keys))
}
fn select_from_bytes(raw: &[u8]) -> Result<CadReferenceProposal> {
    if raw.len() > MAX_CAD_REFERENCE_REQUEST_BYTES {
        return Err(limit("CAD引用请求超过专用CLI输入预算。"));
    }
    let Named(req) = serde_json::from_slice::<Named<Request>>(raw)
        .map_err(|_| invalid("需要严格具名CAD引用请求，禁止未知、重复字段和位置数组。"))?;
    let (source, report, keys) = decode_request(&req)?;
    let evidence = CadDiagnosticEvidence {
        source_sha256: Some(&req.source_sha256),
        report_sha256: Some(&req.report_sha256),
        source_bytes: Some(&source),
    };
    // The existing library verifies both original byte digests, reconciles
    // every diagnostic source record and validates only selected Line
    // fragments. No duplicate geometry logic is introduced here.
    select_cad_reference_lines(&report, &evidence, &keys)
}
/// Dedicated raw stdin CLI route (caller reads at most limit+1 bytes). Never
/// truncate output inventory to fit: a response over budget is a refusal.
pub fn run_cad_reference_request(raw: &[u8]) -> Result<CadReferenceProposal> {
    let p = select_from_bytes(raw)?;
    let encoded = serde_json::to_vec(&p).map_err(|_| invalid("CAD引用报告无法编码。"))?;
    if encoded.len() > MAX_CAD_REFERENCE_RESPONSE_BYTES {
        return Err(limit("完整CAD引用清单超过输出预算；不会截断来源覆盖。"));
    }
    Ok(p)
}
/// Dedicated local read-only review transport. The original user text is
/// still routed by ask. A supplied concept height is a declaration only.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UserReviewRequest {
    input: String,
    source: Named<Request>,
    height: Named<HeightRequest>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum HeightState {
    Unknown,
    UserConceptual,
    DeclaredSourceHeight,
    ConflictingDimensions,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeightRequest {
    state: HeightState,
    height_mm: Option<u64>,
}
pub fn run_cad_user_review_request(raw: &[u8]) -> Result<crate::cad_user_review::CadUserReview> {
    use crate::{
        architectural_reference_box::{AssumedHeight, HeightBasis},
        cad_height_decision::CadHeightInput,
    };
    if raw.len() > MAX_CAD_REFERENCE_REQUEST_BYTES {
        return Err(limit("CAD审阅请求超过专用CLI输入预算"));
    }
    let Named(req) = serde_json::from_slice::<Named<UserReviewRequest>>(raw)
        .map_err(|_| invalid("CAD审阅请求须为严格具名记录"))?;
    if req.input.len() > MAX_INPUT_BYTES {
        return Err(limit("自然语言输入超过预算"));
    }
    let input = match (req.height.0.state, req.height.0.height_mm) {
        (HeightState::Unknown, None) => CadHeightInput::Unknown,
        (HeightState::UserConceptual, Some(h)) => CadHeightInput::UserConceptual(AssumedHeight {
            height_mm: h,
            basis: HeightBasis::UserExplicitConceptual,
        }),
        (HeightState::DeclaredSourceHeight, None) => CadHeightInput::DeclaredSourceHeight,
        (HeightState::ConflictingDimensions, None) => CadHeightInput::ConflictingDimensions,
        _ => return Err(invalid("高度状态与明示概念值不一致")),
    };
    let req_source = req.source.0;
    let (source, report, keys) = decode_request(&req_source)?;
    let evidence = CadDiagnosticEvidence {
        source_sha256: Some(&req_source.source_sha256),
        report_sha256: Some(&req_source.report_sha256),
        source_bytes: Some(&source),
    };
    Ok(crate::cad_user_review::review_cad_for_user(
        &req.input, &report, &evidence, &keys, &input,
    ))
}
/// Optional *small* MCP profile. The caller must still use the original
/// strict_json frame decoder before passing Value. No multi-frame
/// assembly, dynamic fetch, or frame-limit bypass. The real 353KiB paired
/// raw fixture cannot fit this profile; use the dedicated local CLI.
pub fn run_cad_reference_mcp_request(arguments: Value) -> Result<CadReferenceProposal> {
    let raw = serde_json::to_vec(&arguments).map_err(|_| invalid("CAD引用参数无法编码。"))?;
    if raw.len() > MCP_ARGUMENT_BYTES {
        return Err(limit(
            "CAD引用原始资料超出64KiB MCP帧预算，请使用专用本地CLI。",
        ));
    }
    let p = run_cad_reference_request(&raw)?;
    // MCP current response embeds the report JSON as a text string, so
    // budget its escaped wire representation, not merely unescaped bytes.
    let text = serde_json::to_string(&p).map_err(|_| invalid("CAD引用报告无法编码。"))?;
    let quoted = serde_json::to_vec(&text).map_err(|_| invalid("CAD引用报告无法编码。"))?;
    if quoted.len() > MCP_RESPONSE_QUOTED_BYTES {
        return Err(limit(
            "完整CAD引用清单超出MCP响应预算，请使用专用CLI；不截断来源覆盖。",
        ));
    }
    Ok(p)
}
/// Shared declaration-only input schema. For MCP the independent overall
/// 64KiB frame/response ceiling further constrains this per-field schema.
pub fn cad_reference_request_schema() -> Value {
    let sha = json!({"type":"string","pattern":"^[0-9a-f]{64}$","minLength":64,"maxLength":64});
    let hex = |max: usize| json!({"type":"string","pattern":"^(?:[0-9a-f]{2})+$","minLength":2,"maxLength":2*max});
    json!({"type":"object","additionalProperties":false,"required":["sourceHex","reportHex","sourceSha256","reportSha256","selections"],
        "properties":{
            "sourceHex":hex(MAX_SOURCE_BYTES),"reportHex":hex(MAX_REPORT_BYTES),"sourceSha256":sha,"reportSha256":sha,
            "selections":{"type":"array","minItems":1,"maxItems":MAX_SELECTIONS,"items":{"type":"object","additionalProperties":false,
                "required":["source_ordinal","fragment_index"],"properties":{
                    "source_ordinal":{"type":"integer","minimum":1,"maximum":MAX_SAFE_INTEGER},
                    "fragment_index":{"type":"integer","minimum":0,"maximum":MAX_SAFE_INTEGER}
                }}}
        },
        "description":"Read-only explicit source fragment selection. Raw bytes in lowercase hex, both expected SHA-256 digests, no paths or host actions. Existing MCP 64 KiB frame/response budget applies; larger data uses a bounded local CLI."
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad_diagnostic::{CadImportReadiness, CadSourceBinding};
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    const RAW: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SOURCE: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    const SOURCE_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
    const REPORT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
    fn hex(raw: &[u8]) -> String {
        let mut h = String::with_capacity(raw.len() * 2);
        for b in raw {
            write!(&mut h, "{b:02x}").unwrap();
        }
        h
    }
    fn request() -> Value {
        json!({"sourceHex":hex(SOURCE),"reportHex":hex(RAW),"sourceSha256":SOURCE_SHA,"reportSha256":REPORT_SHA,
            "selections":[{"source_ordinal":116,"fragment_index":0},{"source_ordinal":12,"fragment_index":0}]})
    }
    fn run(v: Value) -> Result<CadReferenceProposal> {
        run_cad_reference_request(&serde_json::to_vec(&v).unwrap())
    }
    #[test]
    fn actual_large_pair_preserves_bytes_keys_and_full_inventory() {
        assert_eq!((SOURCE.len(), RAW.len()), (86949, 266405));
        let v = request();
        let encoded = serde_json::to_vec(&v).unwrap();
        assert_eq!(encoded.len(), 707001);
        let p = run_cad_reference_request(&encoded).unwrap();
        assert_eq!(
            p.diagnostic.identity.source_binding,
            CadSourceBinding::ReceiptDigestsMatch
        );
        assert_eq!(p.diagnostic.identity.actual_report_sha256, REPORT_SHA);
        assert_eq!(
            p.diagnostic.identity.actual_source_sha256.as_deref(),
            Some(SOURCE_SHA)
        );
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
        assert_eq!(p.lines[0].selection.source_ordinal, 116);
        assert_eq!(p.lines[0].source_handle, "5E");
        assert_eq!(p.lines[0].start_m, [3.6, -0.15, 0.]);
        assert_eq!(p.lines[1].selection.source_ordinal, 12);
        assert_eq!(p.lines[1].source_handle, "AB");
        assert!(!p.executable && !p.native_geometry_imported && !p.three_dimensional_model);
        assert_eq!(
            run_cad_reference_mcp_request(v).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
    }
    #[test]
    fn strict_keys_bytes_and_no_authority() {
        let v = request();
        for (key, value) in [
            ("path", json!("/tmp/source.dxf")),
            ("url", json!("https://example.org/source")),
            ("commit", json!(true)),
            ("sourceSha256", json!("0".repeat(64))),
            ("reportSha256", json!("0".repeat(64))),
            ("sourceHex", json!("ABC0")),
            ("reportHex", json!("abc")),
            ("sourceHex", json!("")),
            ("selections", json!([[116, 0]])),
            (
                "selections",
                json!([{"source_ordinal":116,"fragment_index":0,"id":"x"}]),
            ),
            (
                "selections",
                json!([{"source_ordinal":116,"fragment_index":0},{"source_ordinal":116,"fragment_index":0}]),
            ),
            (
                "selections",
                json!([{"source_ordinal":999999,"fragment_index":0}]),
            ),
        ] {
            let mut bad = v.clone();
            bad[key] = value;
            assert!(run(bad).is_err(), "{key}");
        }
        let raw = serde_json::to_string(&v).unwrap();
        assert!(run_cad_reference_request(
            format!("{{\"sourceSha256\":\"{SOURCE_SHA}\",{}", &raw[1..]).as_bytes()
        )
        .is_err());
        assert!(run_cad_reference_request(format!("{raw} null").as_bytes()).is_err());
        assert!(run_cad_reference_request(&[0xff]).is_err());
        assert!(
            run_cad_reference_request(&vec![b' '; MAX_CAD_REFERENCE_REQUEST_BYTES + 1]).is_err()
        );
        // The outer transport can be valid and both supplied hashes match,
        // but duplicate keys inside the original diagnostic report still fail
        // the real reconciler; no Value reserialization hides the duplicate.
        let mut report = b"{\"inspection_only\":true,".to_vec();
        report.extend(&RAW[1..]);
        let mut bad = v;
        bad["reportHex"] = json!(hex(&report));
        bad["reportSha256"] = json!(hex(&Sha256::digest(&report)));
        assert!(run(bad).is_err());
    }
}
