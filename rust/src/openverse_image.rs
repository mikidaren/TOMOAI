use super::{bad, pinned_public_get, prepare, public_label, sha, HttpAttempt, MAX_RESPONSE};
use crate::types::{ErrorCode, Fault, Result};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

const ENDPOINT: &str = "https://api.openverse.org/v1/images/";

/// Candidate selection can supply only a host-resolved title from the same-run
/// search ledger. This is never an independent identity or licensing decision.
pub(crate) fn prepare_search(
    bytes: &[u8],
    candidate: Option<(u64, &str, Option<crate::reference_identity::WikiLanguage>)>,
) -> Result<Value> {
    let (bound, _, _) = prepare(bytes)?;
    let subject = &bound.public_query;
    let (query, selection) = match candidate {
        Some((id, title, lang)) if id > 0 && public_label(title) => {
            let mut selection = json!({"page_id":id,"title":title,"subject_match_verified":false});
            if let Some(lang) = lang {
                selection["page_link_language"] = json!(lang);
            }
            (title, selection)
        }
        Some(_) => return Err(bad("invalid returned public subject candidate")),
        None => (subject.as_str(), Value::Null),
    };
    let manifest = json!({"schema":"tomoai.openverse-image-disclosure/1",
        "endpoint":ENDPOINT,"public_query":query,"original_public_subject":subject,
        "original_request_sha256":sha(bytes),"candidate_selection":selection,
        "page_size":5,"max_response_bytes":MAX_RESPONSE,"timeout_seconds":15});
    Ok(json!({"schema":"tomoai.openverse-image-prepared/1",
        "disclosure_sha256":sha(&serde_json::to_vec(&manifest).unwrap()),
        "disclosure_manifest":manifest,"requires_operator_disclosure_approval":true,
        "actual_network_calls":0,"execution_authorized":false,"model_calls":0}))
}
pub fn prepare_openverse_images(bytes: &[u8]) -> Result<Value> {
    prepare_search(bytes, None)
}
pub(crate) fn run_search(
    bytes: &[u8],
    curl: &Path,
    pin: &str,
    approval: &str,
    candidate: Option<(u64, &str, Option<crate::reference_identity::WikiLanguage>)>,
) -> Result<(Value, Option<Vec<u8>>)> {
    let p = prepare_search(bytes, candidate)?;
    if p["disclosure_sha256"] != approval {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact Openverse disclosure approval required",
        ));
    }
    let query = p["disclosure_manifest"]["public_query"].as_str().unwrap();
    let attempt = pinned_public_get(
        curl,
        pin,
        ENDPOINT,
        &[format!("q={query}"), "page_size=5".into()],
    )?;
    Ok(match attempt {
        HttpAttempt::Failed(state, elapsed, status, exit) => (
            json!({
            "schema":"tomoai.openverse-image-search/1","state":if status==Some(429){"rate_limited_no_replay"}else{state},
            "disclosure_sha256":approval,"transport_attempts":1,"verified_http_successes":0,
            "http_status":status,"transport_exit_code":exit,"elapsed_ms":elapsed,"retry_allowed":false}),
            None,
        ),
        HttpAttempt::Success(body, elapsed) => {
            let parsed = parse_leads(&body);
            let state = match &parsed {
                Ok((_, 0, _)) => "no_candidates",
                Ok((_, _, leads)) if leads.is_empty() => "metadata_rows_unusable",
                Ok(_) => "image_candidates",
                Err(_) => "invalid_response_no_replay",
            };
            let parsed_ok = parsed.is_ok();
            let (count, returned, leads) = parsed.unwrap_or_default();
            let eligible = leads
                .iter()
                .filter(|x| x["acquisition_eligible"] == true)
                .count();
            (
                json!({"schema":"tomoai.openverse-image-search/1","state":state,
                "disclosure_sha256":approval,"transport_attempts":1,"verified_http_successes":1,"http_status":200,
                "response_bytes":body.len(),"response_sha256":sha(&body),"reported_result_count":count,
                "returned_result_count":parsed_ok.then_some(returned),"admitted_candidate_count":leads.len(),
                "omitted_metadata_count":parsed_ok.then_some(returned.saturating_sub(leads.len())),"eligible_acquisition_count":eligible,
                "leads":leads,"elapsed_ms":elapsed,"retry_allowed":false,"more_not_requested":true,
                "source_identity_verified":false,"legal_reuse_cleared":false}),
                Some(body),
            )
        }
    })
}
pub fn run_openverse_images(bytes: &[u8], curl: &Path, pin: &str, approval: &str) -> Result<Value> {
    run_search(bytes, curl, pin, approval, None).map(|(r, _)| r)
}
/// Optional operator-selected fresh directory keeps the bounded public API
/// response local, not in a provider frame. No raw asset is downloaded.
pub fn run_openverse_images_retained(
    bytes: &[u8],
    curl: &Path,
    pin: &str,
    approval: &str,
    out: &Path,
) -> Result<Value> {
    use std::{fs, io::Write};
    let prep = prepare_openverse_images(bytes)?;
    if prep["disclosure_sha256"] != approval {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact Openverse disclosure approval required",
        ));
    }
    if !out.is_absolute() {
        return Err(bad("absolute fresh metadata output directory required"));
    }
    fs::create_dir(out).map_err(|_| bad("new metadata directory required"))?;
    let save = |name: &str, data: &[u8]| -> Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out.join(name))
            .map_err(|_| bad("new metadata receipt required"))?;
        f.write_all(data)
            .map_err(|_| bad("metadata receipt write failed"))
    };
    save("disclosure.json", &serde_json::to_vec(&prep).unwrap())?;
    let (mut r, raw) = run_search(bytes, curl, pin, approval, None)?;
    if let Some(raw) = raw {
        save("response.json", &raw)?;
        r["raw_metadata_file"] = json!("response.json");
        r["raw_metadata_provider_egress_authorized"] = json!(false);
    }
    save("receipt.json", &serde_json::to_vec(&r).unwrap())?;
    Ok(r)
}
fn text(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
}
// Reference-only metadata may contain a valid HTTP URL or an @ in the
// path (e.g. Flickr account IDs); neither changes the strict HTTPS fetch gate.
fn reported_url(v: &Value) -> Option<&str> {
    let s = text(v, 2048)?;
    let rest = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()
        && !authority.contains('@')
        && !s.contains(['\\', '<', '>'])
        && !s.chars().any(char::is_whitespace))
    .then_some(s)
}
fn https(v: &Value) -> Option<&str> {
    reported_url(v).filter(|s| s.starts_with("https://"))
}
/// API metadata is untrusted; only bounded literal fields, not instructions.
fn parse_leads(raw: &[u8]) -> Result<(Option<u64>, usize, Vec<Value>)> {
    let v = crate::request::strict_json_bounded(raw, MAX_RESPONSE)
        .map_err(|_| bad("invalid bounded Openverse result"))?;
    let results = v["results"]
        .as_array()
        .filter(|x| x.len() <= 5)
        .ok_or_else(|| bad("Openverse result budget or shape"))?;
    let mut ids = BTreeSet::new();
    let mut leads = Vec::new();
    for (ordinal, row) in results.iter().enumerate() {
        if !row.is_object() {
            continue;
        }
        let id = text(&row["id"], 64);
        let title = text(&row["title"], 300);
        let page = reported_url(&row["foreign_landing_url"]);
        let asset = reported_url(&row["url"]);
        if id.is_none() && title.is_none() && page.is_none() && asset.is_none() {
            continue;
        }
        if id.is_some_and(|id| !ids.insert(id)) {
            continue;
        }
        let id_local = ordinal + 1;
        let mut lead = json!({"lead_id":id_local,"provider_asset_id":id,"title":title,
            "source_page":page,"asset_url":asset,"source":text(&row["source"],80),
            "creator":text(&row["creator"],240),"reported_license":text(&row["license"],32),
            "reported_license_version":text(&row["license_version"],16),
            "reported_license_url":reported_url(&row["license_url"]),"reported_attribution":text(&row["attribution"],512),
            "dimensions_px":match(row["width"].as_u64(),row["height"].as_u64()){(Some(w),Some(h)) if w>0&&h>0=>json!([w,h]),_=>Value::Null},
            "candidate_only":true,"subject_identity":"unverified","physical_photo_verified":false,"license_independently_verified":false});
        let request = request_for_lead(&lead);
        let eligible = request.is_ok();
        if let Err(e) = request {
            lead["access_reason"] = json!(e.message);
        }
        lead["acquisition_eligible"] = json!(eligible);
        lead["access_state"] = json!(if eligible {
            "supported_local_image_candidate"
        } else {
            "reference_only"
        });
        leads.push(lead);
    }
    Ok((v["result_count"].as_u64(), results.len(), leads))
}
// The page must name the very photo in the returned CDN URL, rather than a
// profile, album, redirect, or an unrelated image. Only lexical binding.
fn flickr_source_page_matches(page: &str, id: &str) -> bool {
    let Some(rest) = page.strip_prefix("https://www.flickr.com/photos/") else {
        return false;
    };
    let mut parts = rest.strip_suffix('/').unwrap_or(rest).split('/');
    let Some(account) = parts.next() else {
        return false;
    };
    let Some(photo) = parts.next() else {
        return false;
    };
    let account_ok = if let Some((number, suffix)) = account.split_once('@') {
        !number.is_empty()
            && number.len() <= 20
            && number.bytes().all(|c| c.is_ascii_digit())
            && suffix.len() == 3
            && suffix.starts_with('N')
            && suffix.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    } else {
        !account.is_empty()
            && account.len() <= 80
            && account != "me"
            && account
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    };
    account_ok && photo == id && parts.next().is_none()
}
/// Build only from actual retained search rows. Rights reflect aggregator
/// metadata, not an independently reconciled upstream license.
pub(crate) fn request_for_lead(lead: &Value) -> Result<Value> {
    let id = lead["lead_id"]
        .as_u64()
        .filter(|n| (1..=5).contains(n))
        .ok_or_else(|| bad("Openverse lead ID"))?;
    if text(&lead["provider_asset_id"], 64).is_none()
        || text(&lead["title"], 300).is_none()
        || https(&lead["source_page"]).is_none()
    {
        return Err(bad("missing complete HTTPS image reference metadata"));
    }
    let asset = https(&lead["asset_url"]).ok_or_else(|| bad("HTTPS image URL absent"))?;
    let origin = if asset.starts_with("https://upload.wikimedia.org/") {
        "wikimedia_commons_images"
    } else if asset.starts_with("https://images.adsttc.com/") {
        "arch_daily_images"
    } else if let Some(id) = crate::public_source_acquisition::flickr_rendition_photo_id(asset) {
        if lead["source"] != "flickr"
            || !flickr_source_page_matches(lead["source_page"].as_str().unwrap_or(""), id)
        {
            return Err(bad("Flickr media and public photo page do not match"));
        }
        "flickr_openverse_images"
    } else {
        return Err(bad("image host is reference-only"));
    };
    let path = asset.split('?').next().unwrap_or("").to_ascii_lowercase();
    let media = if path.ends_with(".jpg") || path.ends_with(".jpeg") {
        "jpeg"
    } else if path.ends_with(".png") {
        "png"
    } else {
        return Err(bad("image type is reference-only"));
    };
    let license = lead["reported_license"].as_str().unwrap_or("");
    let version = lead["reported_license_version"].as_str().unwrap_or("");
    let basis = match (license, version) {
        ("by" | "by-sa", "4.0" | "3.0" | "2.0") => {
            format!("https://creativecommons.org/licenses/{license}/{version}")
        }
        ("cc0", "1.0") => "https://creativecommons.org/publicdomain/zero/1.0".into(),
        _ => return Err(bad("license metadata is reference-only")),
    };
    if lead["reported_license_url"]
        .as_str()
        .map(|s| s.trim_end_matches('/'))
        != Some(basis.as_str())
    {
        return Err(bad("Openverse reported license URL differs"));
    }
    let creator = text(&lead["creator"], 240).ok_or_else(|| bad("reported creator absent"))?;
    let req = json!({"schema":"tomoai.public-source-acquisition/1","origin":origin,"url":asset,
        "source_id":format!("openverse-image-{id}"),"publisher":lead["source"].as_str().unwrap_or("Openverse"),
        "title":lead["title"],"media":media,"extraction":"none",
        "rights":{"kind":"declared_license","identifier":if license=="cc0"{"CC0-1.0".into()}else{format!("CC-{}-{}",license.to_ascii_uppercase(),version)},
            "basisUrl":basis,"attribution":format!("{} by {creator}; source page: {}",lead["title"].as_str().unwrap_or(""),lead["source_page"].as_str().unwrap_or("")),
            "scopeNote":"Openverse reported metadata only. Local reference; no independent license, subject, view, or reuse verification."}});
    crate::public_source_acquisition::prepare_openverse_source_acquisition(
        &serde_json::to_vec(&req).unwrap(),
    )?;
    Ok(req)
}
pub(crate) fn local_decode(report: &Value, root: &Path, lead: &Value) -> Result<Value> {
    decode_candidate_asset(report, root, lead).map(|(review, _, _)| review)
}

/// Local readback of the exact acquired source, never a provider grant.
pub(crate) fn decode_candidate_asset(
    report: &Value,
    root: &Path,
    lead: &Value,
) -> Result<(Value, crate::source_receipt::SourceReceipt, Vec<u8>)> {
    use crate::source_receipt::{parse_source_receipt, verify_supplied_bytes, ByteCheck};
    let raw =
        crate::public_source_acquisition::bounded_file(&root.join("source.bin"), 4 * 1024 * 1024)?;
    let receipt = parse_source_receipt(&report["source_receipt"].to_string())?;
    if verify_supplied_bytes(&receipt, Some(&raw))? != ByteCheck::ByteIdentityMatches {
        return Err(bad("retained image digest mismatch"));
    }
    let (w, h, rgb) = match report["source_receipt"]["acquisition"]["mediaType"].as_str() {
        Some("image/jpeg") => crate::reference_image_roi::decoded_jpeg(&raw)?,
        Some("image/png") => crate::reference_input::decode(&raw)?,
        _ => return Err(bad("unexpected local image type")),
    };
    let review = json!({"state":"downloaded_and_decode_checked","lead_id":lead["lead_id"],"source_id":report["source_receipt"]["sourceId"],
        "encoded_sha256":sha(&raw),"decoded_rgb_sha256":sha(&rgb),"dimensions_px":[w,h],
        "reported_dimensions_match":lead["dimensions_px"].as_array().map(|_|lead["dimensions_px"]==json!([w,h])),
        "source_page":lead["source_page"],"reported_license":lead["reported_license"],
        "building_identity_verified":false,"physical_photo_verified":false,"view_epoch_binding_verified":false,
        "license_independently_verified":false,"raw_bytes_exposed":false,"provider_egress_authorized":false,"execution_authorized":false});
    Ok((review, receipt, raw))
}
/// Cold local operator selection from actual retained Openverse metadata.
/// The owner pins the previous receipt; this does not authenticate an external
/// publisher or grant any model access to the image bytes.
fn retained_lead(root: &Path, expected_sha: &str, id: u16) -> Result<(Value, Value)> {
    use crate::public_source_acquisition::bounded_file;
    if !root.is_absolute() || !std::fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(bad("absolute retained metadata directory required"));
    }
    let bytes = bounded_file(&root.join("receipt.json"), MAX_RESPONSE)?;
    if sha(&bytes) != expected_sha {
        return Err(bad("retained Openverse receipt SHA differs"));
    }
    let r = crate::request::strict_json_bounded(&bytes, MAX_RESPONSE)
        .map_err(|_| bad("invalid retained search receipt"))?;
    if r["schema"] != "tomoai.openverse-image-search/1"
        || r["state"] != "image_candidates"
        || r["http_status"] != 200
        || r["verified_http_successes"] != 1
        || r["transport_attempts"] != 1
        || r["raw_metadata_file"] != "response.json"
    {
        return Err(bad("successful retained raw Openverse metadata required"));
    }
    let disclosure = crate::request::strict_json_bounded(
        &bounded_file(&root.join("disclosure.json"), MAX_RESPONSE)?,
        MAX_RESPONSE,
    )
    .map_err(|_| bad("invalid retained search disclosure"))?;
    let m = &disclosure["disclosure_manifest"];
    if disclosure["schema"] != "tomoai.openverse-image-prepared/1"
        || m["schema"] != "tomoai.openverse-image-disclosure/1"
        || m["endpoint"] != ENDPOINT
        || m["page_size"] != 5
        || disclosure["disclosure_sha256"] != r["disclosure_sha256"]
        || disclosure["disclosure_sha256"] != sha(&serde_json::to_vec(m).unwrap())
    {
        return Err(bad("retained search disclosure differs"));
    }
    let raw = bounded_file(&root.join("response.json"), MAX_RESPONSE)?;
    if r["response_sha256"] != sha(&raw) || r["response_bytes"] != raw.len() {
        return Err(bad("retained metadata bytes differ"));
    }
    let (_, returned, rows) = parse_leads(&raw)?;
    if r["returned_result_count"] != returned {
        return Err(bad("retained metadata count differs"));
    }
    let lead = rows
        .into_iter()
        .find(|x| x["lead_id"] == id)
        .ok_or_else(|| bad("lead absent from actual retained response"))?;
    let prior = r["leads"]
        .as_array()
        .and_then(|xs| xs.iter().find(|x| x["lead_id"] == id))
        .ok_or_else(|| bad("lead absent from retained receipt"))?;
    // Capability eligibility may change with the program; raw metadata may not.
    for key in [
        "provider_asset_id",
        "title",
        "source_page",
        "asset_url",
        "source",
        "creator",
        "reported_license",
        "reported_license_version",
        "reported_license_url",
        "reported_attribution",
        "dimensions_px",
    ] {
        if lead[key] != prior[key] {
            return Err(bad("retained lead metadata differs"));
        }
    }
    let req = request_for_lead(&lead)?;
    Ok((lead, req))
}
/// This is an explicit local operator action, not an MCP/model capability.
/// One attempt per retained search directory, and one new image output.
pub fn acquire_retained_openverse_image(
    root: &Path,
    receipt_sha: &str,
    id: u16,
    curl: &Path,
    curl_pin: &str,
    out: &Path,
) -> Result<Value> {
    use crate::public_source_acquisition::{
        bounded_file, prepare_openverse_source_acquisition, run_openverse_source_acquisition,
    };
    use std::{fs, io::Write};
    if !root.is_absolute() || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(bad("absolute retained metadata directory required"));
    }
    let root =
        fs::canonicalize(root).map_err(|_| bad("retained metadata directory unavailable"))?;
    let (lead, req) = retained_lead(&root, receipt_sha, id)?;
    if !curl.is_absolute() || sha(&bounded_file(curl, 64 * 1024 * 1024)?) != curl_pin {
        return Err(bad("pinned public carrier differs"));
    }
    if !out.is_absolute()
        || !out.parent().is_some_and(Path::is_dir)
        || !matches!(fs::symlink_metadata(out),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    {
        return Err(bad("fresh absolute image output required"));
    }
    let request = serde_json::to_vec(&req).unwrap();
    let prep = prepare_openverse_source_acquisition(&request)?;
    let mut attempt = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("openverse-image-acquisition-attempt.json"))
        .map_err(|_| bad("retained search image attempt already consumed"))?;
    let marker = json!({"schema":"tomoai.openverse-local-image-attempt/1","search_receipt_sha256":receipt_sha,"lead_id":id,
        "acquisition_disclosure_sha256":prep["disclosure_sha256"],"automatic_replay_authorized":false});
    attempt
        .write_all(&serde_json::to_vec(&marker).unwrap())
        .and_then(|_| attempt.sync_all())
        .map_err(|_| bad("local image attempt record failed"))?;
    let report = run_openverse_source_acquisition(
        &request,
        curl,
        curl_pin,
        prep["disclosure_sha256"].as_str().unwrap(),
        out,
    )?;
    let image = if report["state"] == "source_bytes_acquired" {
        local_decode(&report,out,&lead).unwrap_or_else(|_|json!({"state":"local_decode_unverified_source_retained","physical_photo_verified":false}))
    } else {
        Value::Null
    };
    let result = json!({"schema":"tomoai.openverse-local-image-acquisition/1","search_receipt_sha256":receipt_sha,"lead_id":id,"selected_public_metadata":lead,
        "receipt":report,"local_image":image,"automatic_replay_authorized":false,"raw_image_provider_egress_authorized":false,"identity_verified":false,"license_independently_verified":false,"execution_authorized":false});
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out.join("local-image-review.json"))
        .map_err(|_| bad("local image review output failed"))?;
    f.write_all(&serde_json::to_vec(&result).unwrap())
        .map_err(|_| bad("local image review write failed"))?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Vec<u8> {
        serde_json::to_vec(&json!({"schema":"tomoai.reference-public-discovery/1","prompt":"上网找资料，帮我做蓝河市立图书馆的可调概念模型。","allow_named_public_fallback":true})).unwrap()
    }
    #[test]
    fn returned_image_metadata_is_not_identity_or_reuse_and_unsupported_host_is_reference_only() {
        let mut good = json!({"id":"example-1","title":"Public building view","foreign_landing_url":"https://commons.wikimedia.org/w/index.php?curid=123","url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/Public_building.jpg","source":"wikimedia","creator":"Example author","license":"by-sa","license_version":"4.0","license_url":"https://creativecommons.org/licenses/by-sa/4.0/","attribution":"Public building view by Example author","width":800,"height":650});
        let mut other = good.clone();
        other["id"] = json!("example-2");
        other["url"] = json!("https://unsupported.example/public.jpg");
        let raw = serde_json::to_vec(&json!({"result_count":100,"results":[good.clone(),other]}))
            .unwrap();
        let (count, returned, rows) = parse_leads(&raw).unwrap();
        assert_eq!(returned, 2);
        assert_eq!(count, Some(100));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["acquisition_eligible"], true);
        assert_eq!(rows[0]["subject_identity"], "unverified");
        assert_eq!(rows[0]["license_independently_verified"], false);
        assert_eq!(rows[1]["access_state"], "reference_only");
        assert!(request_for_lead(&rows[1]).is_err());
        let req = request_for_lead(&rows[0]).unwrap();
        assert_eq!(req["url"], good["url"]);
        assert_eq!(req["rights"]["kind"], "declared_license");
        assert_eq!(req["rights"]["identifier"], "CC-BY-SA-4.0");
        good["license_url"] = json!("https://creativecommons.org/licenses/by/4.0/");
        let (_, _, rows) =
            parse_leads(&serde_json::to_vec(&json!({"results":[good]})).unwrap()).unwrap();
        assert_eq!(rows[0]["access_state"], "reference_only");
    }
    #[test]
    fn flickr_public_rendition_requires_matched_photo_page_and_open_license() {
        let mut lead = json!({"lead_id":1,"provider_asset_id":"fixture","title":"Public building","source":"flickr","creator":"Example author",
            "source_page":"https://www.flickr.com/photos/1234@N00/987654321","asset_url":"https://live.staticflickr.com/1234/987654321_abcdef0123_b.jpg",
            "reported_license":"by-sa","reported_license_version":"2.0","reported_license_url":"https://creativecommons.org/licenses/by-sa/2.0/"});
        let req = request_for_lead(&lead).unwrap();
        assert_eq!(req["origin"], "flickr_openverse_images");
        assert_eq!(req["rights"]["identifier"], "CC-BY-SA-2.0");
        // A stand-alone arbitrary generic source request cannot use Flickr.
        assert!(
            crate::public_source_acquisition::prepare_source_acquisition(
                &serde_json::to_vec(&req).unwrap()
            )
            .is_err()
        );
        for asset in [
            "https://live.staticflickr.com.evil.example/1234/987654321_abcdef0123_b.jpg",
            "https://live.staticflickr.com/1234/987654321_abcdef0123_o.jpg",
            "https://live.staticflickr.com/1234/123456789_abcdef0123_b.jpg",
            "https://live.staticflickr.com/1234/987654321_abcdef0123_b.jpg?x=1",
            "https://live.staticflickr.com/1234/../987654321_abcdef0123_b.jpg",
        ] {
            let mut bad = lead.clone();
            bad["asset_url"] = json!(asset);
            assert!(request_for_lead(&bad).is_err(), "{asset}");
        }
        lead["reported_license"] = json!("by-nc-nd");
        lead["reported_license_url"] = json!("https://creativecommons.org/licenses/by-nc-nd/2.0/");
        assert!(request_for_lead(&lead).is_err());
    }
    #[test]
    #[ignore = "actual earlier public image bytes/receipt; cold local read only"]
    fn actual_retained_public_image_redecodes_with_typed_source_and_bytes() {
        let root = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_OPENVERSE_EXISTING_IMAGE_ROOT").unwrap(),
        );
        let pin = std::env::var("TOMOAI_OPENVERSE_EXISTING_IMAGE_REVIEW_SHA").unwrap();
        let raw = crate::public_source_acquisition::bounded_file(
            &root.join("local-image-review.json"),
            256 * 1024,
        )
        .unwrap();
        assert_eq!(sha(&raw), pin);
        let saved: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(saved["receipt"]["verified_http_successes"], 1);
        let (review, source, bytes) =
            decode_candidate_asset(&saved["receipt"], &root, &saved["selected_public_metadata"])
                .unwrap();
        assert_eq!(review, saved["local_image"]);
        assert_eq!(
            serde_json::to_value(&source).unwrap(),
            saved["receipt"]["source_receipt"]
        );
        assert_eq!(sha(&bytes), review["encoded_sha256"].as_str().unwrap());
        assert_eq!(review["provider_egress_authorized"], false);
        assert_eq!(
            sha(&crate::public_source_acquisition::bounded_file(
                &root.join("local-image-review.json"),
                256 * 1024
            )
            .unwrap()),
            pin
        );
    }
    #[test]
    #[ignore = "actual frozen public Openverse retained response, no network"]
    fn actual_seattle_retained_metadata_reclassifies_four_images_without_fetch() {
        let root =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_OPENVERSE_RETAINED_ROOT").unwrap());
        let pin = std::env::var("TOMOAI_OPENVERSE_RETAINED_RECEIPT_SHA").unwrap();
        assert!(retained_lead(&root, &pin, 1).is_err());
        assert!(retained_lead(&root, &pin, 6).is_err());
        for id in 2..=5 {
            let (lead, req) = retained_lead(&root, &pin, id).unwrap();
            assert_eq!(lead["acquisition_eligible"], true);
            assert_eq!(req["origin"], "flickr_openverse_images");
            assert_eq!(req["rights"]["identifier"], "CC-BY-SA-2.0");
            assert_eq!(req["url"], lead["asset_url"]);
        }
        assert!(retained_lead(&root, &"0".repeat(64), 2).is_err());
        assert!(!root
            .join("openverse-image-acquisition-attempt.json")
            .exists());
    }
    #[test]
    fn optional_catalog_fields_and_reference_urls_do_not_erase_returned_rows() {
        // Openverse's documented catalog title/creator and other metadata can
        // be empty. A legitimate source-page path may contain an @ account ID.
        let raw=serde_json::to_vec(&json!({"result_count":20,"results":[
            {"id":"untitled","title":null,"foreign_landing_url":"https://www.flickr.com/photos/123@N00/42","url":"http://example.test/view.jpg","creator":null,"license":"by","license_version":"4.0"},
            {"id":"no-page","title":"A reference image"},
            {"id":"third","title":"Another photo","foreign_landing_url":"https://user@host.example/file","url":"https://unsupported.example/a.png"},
            null
        ]})).unwrap();
        let (count, returned, rows) = parse_leads(&raw).unwrap();
        assert_eq!((count, returned, rows.len()), (Some(20), 4, 3));
        assert_eq!(
            rows[0]["source_page"],
            "https://www.flickr.com/photos/123@N00/42"
        );
        assert_eq!(rows[0]["asset_url"], "http://example.test/view.jpg");
        assert!(rows[0]["title"].is_null());
        assert!(rows[1]["source_page"].is_null());
        assert!(rows[2]["source_page"].is_null());
        assert!(rows
            .iter()
            .all(|r| r["access_state"] == "reference_only" && r["acquisition_eligible"] == false));
    }
    #[test]
    fn disclosure_binds_original_subject_and_candidate_without_permission_or_replay() {
        let b = input();
        let p = prepare_openverse_images(&b).unwrap();
        assert_eq!(p["disclosure_manifest"]["public_query"], "蓝河市立图书馆");
        let other = prepare_search(&b, Some((1, "Example Library", None))).unwrap();
        assert_ne!(p["disclosure_sha256"], other["disclosure_sha256"]);
        assert_eq!(
            other["disclosure_manifest"]["original_public_subject"],
            "蓝河市立图书馆"
        );
        assert_eq!(
            other["disclosure_manifest"]["candidate_selection"]["subject_match_verified"],
            false
        );
        let err =
            run_openverse_images(&b, Path::new("not-executed"), "wrong", "wrong").unwrap_err();
        assert_eq!(err.code, ErrorCode::WriteNotAuthorized);
    }
}
