//! Wikimedia Commons file-title candidates, license metadata, and local byte
//! admission. A candidate title is not an authenticated architectural identity.
use crate::{
    public_source_acquisition::extract_html_text,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
const LIMIT: usize = 256 * 1024;
fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hex(c: u8) -> bool {
    c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
}
fn text(v: &Value, limit: usize) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
}
fn field<'a>(m: &'a Value, k: &str) -> Option<&'a str> {
    m[k]["value"]
        .as_str()
        .filter(|s| s.len() <= 2048 && !s.chars().any(char::is_control))
}
fn plain(s: &str) -> Option<String> {
    let t = extract_html_text(format!("<p>{s}</p>").as_bytes(), false).ok()?;
    (t.len() <= 240
        && !t.trim().is_empty()
        && !t.chars().any(char::is_control)
        && !t.contains(['<', '>']))
    .then_some(t)
}
pub(crate) fn canonical_upload(s: &str) -> Option<&str> {
    const UTM: &str =
        "?utm_source=commons.wikimedia.org&utm_campaign=imageinfo&utm_content=original";
    let url = s.strip_suffix(UTM).unwrap_or(s);
    if url.len() > 2048
        || !url.is_ascii()
        || url.contains(['?', '#', '@', '\\'])
        || url
            .bytes()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_control())
    {
        return None;
    }
    let mut p = url
        .strip_prefix("https://upload.wikimedia.org/wikipedia/commons/")?
        .split('/');
    let (h1, h2, name) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some()
        || h1.len() != 1
        || h2.len() != 2
        || !h2.starts_with(h1)
        || !h2.bytes().all(hex)
        || name.is_empty()
    {
        return None;
    }
    let n = name.to_ascii_lowercase();
    (n.ends_with(".jpg") || n.ends_with(".jpeg") || n.ends_with(".png")).then_some(url)
}
// The API may return a pregenerated width different from the request.
// Validate the exact returned URI, never synthesize a thumbnail URI.
pub(crate) fn canonical_rendition(s: &str) -> Option<&str> {
    const UTM: &str =
        "?utm_source=commons.wikimedia.org&utm_campaign=imageinfo&utm_content=thumbnail";
    let url = s.strip_suffix(UTM).unwrap_or(s);
    if url.len() > 2048
        || !url.is_ascii()
        || url.contains(['?', '#', '@', '\\'])
        || url
            .bytes()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_control())
    {
        return None;
    }
    let mut p = rendition_path(url)?.split('/');
    let (h1, h2, name, rendition) = (p.next()?, p.next()?, p.next()?, p.next()?);
    if p.next().is_some()
        || h1.len() != 1
        || h2.len() != 2
        || !h2.starts_with(h1)
        || !h2.bytes().all(hex)
        || name.is_empty()
    {
        return None;
    }
    let (width, filename) = rendition.split_once("px-")?;
    if !(1..=4096).contains(&width.parse::<u64>().ok()?)
        || width.starts_with('0')
        || !width.bytes().all(|b| b.is_ascii_digit())
        || filename != name
        || !matches!(
            name.rsplit('.').next()?.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png"
        )
    {
        return None;
    }
    Some(url)
}
fn rendition_path(url: &str) -> Option<&str> {
    url.strip_prefix("https://thumb.wikimedia.org/wikipedia/commons/thumb/")
        .or_else(|| url.strip_prefix("https://upload.wikimedia.org/wikipedia/commons/thumb/"))
}
fn bound_rendition<'a>(original: &str, candidate: &'a str, width: u64) -> Option<&'a str> {
    let rendition = canonical_rendition(candidate)?;
    let original = original.strip_prefix("https://upload.wikimedia.org/wikipedia/commons/")?;
    let (parent, filename) = rendition_path(rendition)?.rsplit_once('/')?;
    if parent != original || filename.split_once("px-")?.0.parse::<u64>().ok()? != width {
        return None;
    }
    Some(rendition)
}
fn license(m: &Value) -> Option<Value> {
    if field(m, "Restrictions")? != "" {
        return None;
    }
    let short = field(m, "LicenseShortName")?;
    let l = field(m, "LicenseUrl")?;
    let (slug, canonical, attr) = match (field(m, "License")?, short) {
        ("cc-by-4.0", "CC BY 4.0") => (
            "CC-BY-4.0",
            "https://creativecommons.org/licenses/by/4.0",
            true,
        ),
        ("cc-by-sa-4.0", "CC BY-SA 4.0") => (
            "CC-BY-SA-4.0",
            "https://creativecommons.org/licenses/by-sa/4.0",
            true,
        ),
        ("cc-by-3.0", "CC BY 3.0") => (
            "CC-BY-3.0",
            "https://creativecommons.org/licenses/by/3.0",
            true,
        ),
        ("cc-by-sa-3.0", "CC BY-SA 3.0") => (
            "CC-BY-SA-3.0",
            "https://creativecommons.org/licenses/by-sa/3.0",
            true,
        ),
        ("cc0", "CC0") => (
            "CC0-1.0",
            "https://creativecommons.org/publicdomain/zero/1.0",
            false,
        ),
        _ => return None,
    };
    let https = if let Some(x) = l.strip_prefix("http://creativecommons.org/") {
        format!("https://creativecommons.org/{x}")
    } else {
        l.to_owned()
    };
    let normal = https.trim_end_matches('/');
    if normal != canonical
        && !(slug == "CC0-1.0"
            && normal == "https://creativecommons.org/publicdomain/zero/1.0/deed.en")
    {
        return None;
    }
    if !field(m, "AttributionRequired")?.eq_ignore_ascii_case(if attr { "true" } else { "false" }) {
        return None;
    }
    let author = field(m, "Artist").and_then(plain);
    if attr && author.is_none() {
        return None;
    }
    let credit = field(m, "Credit").and_then(plain);
    Some(
        json!({"identifier":slug,"basis_url":canonical,"author":author,"credit":credit,"attribution_required":attr,"share_alike_required":slug.starts_with("CC-BY-SA"),"license_metadata_reconciled":true,"legal_reuse_cleared":false}),
    )
}
pub(crate) fn parse_leads(raw: &[u8]) -> Result<(Vec<Value>, bool)> {
    let v = strict_json_bounded(raw, LIMIT).map_err(|_| bad("strict Commons metadata response"))?;
    if !v.is_object() || v.get("error").is_some() {
        return Err(bad("Commons API error"));
    }
    let empty = Vec::new();
    let pages = match v.pointer("/query/pages") {
        Some(x) => x
            .as_array()
            .filter(|a| a.len() <= 5)
            .ok_or_else(|| bad("Commons page cap"))?,
        None if v.get("batchcomplete").is_some() => &empty,
        _ => return Err(bad("unexpected Commons response")),
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for p in pages {
        let id = p["pageid"]
            .as_u64()
            .filter(|x| (1..=9_007_199_254_740_991).contains(x))
            .ok_or_else(|| bad("Commons page ID"))?;
        if p["ns"] != 6 || !seen.insert(id) {
            return Err(bad("duplicate or non-file result"));
        }
        let t = text(&p["title"], 240)
            .filter(|s| s.starts_with("File:"))
            .ok_or_else(|| bad("not a file title"))?;
        let i = p["imageinfo"]
            .as_array()
            .filter(|a| a.len() == 1)
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(Value::Null);
        let u = i["url"].as_str().and_then(canonical_upload);
        let n = i["size"].as_u64().unwrap_or(0);
        let w = i["width"].as_u64().unwrap_or(0);
        let h = i["height"].as_u64().unwrap_or(0);
        let mime = i["mime"].as_str().unwrap_or("");
        let upstream = i["sha1"]
            .as_str()
            .filter(|s| s.len() == 40 && s.bytes().all(hex));
        let rights = license(&i["extmetadata"]);
        let original_admissible = (1..=4 * 1024 * 1024).contains(&n)
            && (1..=4096).contains(&w)
            && (1..=4096).contains(&h)
            && w * h <= 8_000_000
            && matches!(mime, "image/jpeg" | "image/png")
            && u.is_some()
            && rights.is_some()
            && upstream.is_some();
        let tw = i["thumbwidth"].as_u64().unwrap_or(0);
        let th = i["thumbheight"].as_u64().unwrap_or(0);
        let rendition = u
            .and_then(|original| bound_rendition(original, i["thumburl"].as_str()?, tw))
            .filter(|_| {
                (1..=4096).contains(&tw)
                    && (1..=4096).contains(&th)
                    && tw * th <= 8_000_000
                    && tw <= w
                    && th <= h
                    && matches!(mime, "image/jpeg" | "image/png")
                    && i["thumbmime"].as_str() == Some(mime)
                    && rights.is_some()
                    && upstream.is_some()
            });
        let use_rendition = !original_admissible && rendition.is_some();
        let mut lead = json!({"page_id":id,"title":t,"citation":format!("https://commons.wikimedia.org/?curid={id}"),"asset_url":u,"bytes":n,"dimensions_px":[w,h],"mime":mime,"upstream_sha1_metadata":upstream,"upload_timestamp":text(&i["timestamp"],40),"rights_metadata":rights,"acquisition_eligible":original_admissible,"physical_photo_verified":false,"subject_identity":"unverified","view_epoch_binding":"unresolved"});
        if use_rendition {
            lead["asset_url"] = json!(rendition);
            lead["bytes"] = Value::Null; // API size is for the original only.
            lead["dimensions_px"] = json!([tw, th]);
            lead["acquisition_eligible"] = json!(true);
            lead["rendition_kind"] = json!("commons_server_generated_thumbnail");
            lead["original_file_metadata"] = json!({"url":u,"bytes":n,"dimensions_px":[w,h],"mime":mime,"sha1_metadata":upstream});
        }
        out.push(lead);
    }
    Ok((out, v.get("continue").is_some()))
}
pub(crate) fn request_for_verified_metadata(lead: &Value) -> Result<Value> {
    if lead["acquisition_eligible"] != true
        || lead["rights_metadata"]["license_metadata_reconciled"] != true
    {
        return Err(bad("file metadata or budget not admitted"));
    }
    let id = lead["page_id"]
        .as_u64()
        .ok_or_else(|| bad("missing file ID"))?;
    let r = &lead["rights_metadata"];
    let media = match lead["mime"].as_str() {
        Some("image/jpeg") => "jpeg",
        Some("image/png") => "png",
        _ => return Err(bad("not JPEG or PNG")),
    };
    let scope_note = if lead["rendition_kind"] == "commons_server_generated_thumbnail" {
        "Server-generated thumbnail returned by Commons imageinfo; not original file bytes. Metadata reconciled on Commons file page. Local reference only; reuse clearance and subject identity are unverified."
    } else {
        "Metadata reconciled on Commons file page. Local reference only; reuse clearance and subject identity are unverified."
    };
    let attribution = format!(
        "{}; Wikimedia Commons file page",
        r["author"].as_str().unwrap_or("See file page for creator")
    );
    Ok(
        json!({"schema":"tomoai.public-source-acquisition/1","origin":"wikimedia_commons_images","url":lead["asset_url"],"source_id":format!("commons-file-{id}"),"publisher":"Wikimedia Commons","title":lead["title"],"media":media,"extraction":"none","rights":{"kind":"declared_license","identifier":r["identifier"],"basisUrl":r["basis_url"],"attribution":attribution,"scopeNote":scope_note}}),
    )
}
pub(crate) fn recheck_image(lead: &Value, report: &Value, root: &std::path::Path) -> Result<Value> {
    use crate::{
        agent_loop::hash,
        public_source_acquisition::bounded_file,
        source_receipt::{parse_source_receipt, verify_supplied_bytes},
    };
    if report["state"] != "source_bytes_acquired" || report["verified_http_successes"] != 1 {
        return Err(bad("no successful image-byte receipt"));
    }
    let raw = bounded_file(&root.join("source.bin"), 4 * 1024 * 1024)?;
    let rec = parse_source_receipt(&report["source_receipt"].to_string())?;
    verify_supplied_bytes(&rec, Some(&raw))?;
    let thumbnail = lead["rendition_kind"] == "commons_server_generated_thumbnail";
    if !thumbnail && Some(raw.len() as u64) != lead["bytes"].as_u64() {
        return Err(bad("Commons original byte size changed"));
    }
    let (w, h, rgb) = match lead["mime"].as_str() {
        Some("image/jpeg") => crate::reference_image_roi::decoded_jpeg(&raw)?,
        Some("image/png") => crate::reference_input::decode(&raw)?,
        _ => return Err(bad("unexpected original image type")),
    };
    if lead["dimensions_px"] != json!([w, h]) {
        return Err(bad("Commons selected image dimensions changed"));
    }
    let mut checked = json!({"state":"downloaded_and_decode_checked","page_id":lead["page_id"],"citation":lead["citation"],"encoded_sha256":hash(&raw),"decoded_rgb_sha256":hash(&rgb),"dimensions_px":[w,h],"bytes":raw.len(),"upstream_sha1_metadata":lead["upstream_sha1_metadata"],"upstream_sha1_independently_rechecked":false,"rights_metadata":lead["rights_metadata"],"physical_photo_verified":false,"building_identity_verified":false,"epoch_view_binding_verified":false,"raw_bytes_exposed":false,"execution_authorized":false});
    if thumbnail {
        checked["rendition_kind"] = lead["rendition_kind"].clone();
        checked["original_file_metadata"] = lead["original_file_metadata"].clone();
        checked["original_bytes_acquired"] = json!(false);
        checked["upstream_sha1_describes_original_only"] = json!(true);
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_original_uses_only_matching_returned_bounded_thumbnail() {
        let original = "https://upload.wikimedia.org/wikipedia/commons/a/ab/View.jpg";
        let thumbnail =
            "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/View.jpg/1280px-View.jpg";
        let mut v = json!({"batchcomplete":true,"query":{"pages":[{
            "pageid":1,"ns":6,"title":"File:View.jpg","imageinfo":[{
                "url":original,"width":6000,"height":4000,"size":8000000,
                "mime":"image/jpeg","sha1":"a".repeat(40),
                "thumburl":thumbnail,"thumbwidth":1280,"thumbheight":853,"thumbmime":"image/jpeg",
                "extmetadata":{"Restrictions":{"value":""},"LicenseShortName":{"value":"CC BY 4.0"},
                  "LicenseUrl":{"value":"https://creativecommons.org/licenses/by/4.0"},
                  "License":{"value":"cc-by-4.0"},"AttributionRequired":{"value":"true"},
                  "Artist":{"value":"Author"}}
            }]
        }]}});
        let lead = parse_leads(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .0
            .remove(0);
        assert_eq!(lead["acquisition_eligible"], true);
        assert_eq!(lead["rendition_kind"], "commons_server_generated_thumbnail");
        assert_eq!(lead["asset_url"], thumbnail);
        assert_eq!(lead["bytes"], Value::Null);
        assert_eq!(lead["original_file_metadata"]["url"], original);
        assert_eq!(lead["original_file_metadata"]["bytes"], 8000000);
        assert_eq!(
            request_for_verified_metadata(&lead).unwrap()["url"],
            thumbnail
        );
        for wrong in [
            "https://upload.wikimedia.org/wikipedia/commons/thumb/c/cd/View.jpg/1280px-View.jpg",
            "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/View.jpg/640px-View.jpg",
            "https://example.com/wikipedia/commons/thumb/a/ab/View.jpg/1280px-View.jpg",
        ] {
            v["query"]["pages"][0]["imageinfo"][0]["thumburl"] = json!(wrong);
            let row = parse_leads(&serde_json::to_vec(&v).unwrap())
                .unwrap()
                .0
                .remove(0);
            assert_eq!(row["acquisition_eligible"], false);
        }
        v["query"]["pages"][0]["imageinfo"][0]["thumburl"] = json!(thumbnail);
        v["query"]["pages"][0]["imageinfo"][0]["thumbheight"] = json!(4097);
        assert_eq!(
            parse_leads(&serde_json::to_vec(&v).unwrap()).unwrap().0[0]["acquisition_eligible"],
            false
        );
    }
    #[test]
    fn bounded_original_asset_urls_and_api_errors() {
        let base = "https://upload.wikimedia.org/wikipedia/commons/a/ab/Public_view.jpg";
        assert_eq!(canonical_upload(base), Some(base));
        assert!(canonical_upload(
            "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/Public_view.jpg"
        )
        .is_none());
        assert!(
            canonical_upload("https://example.com/wikipedia/commons/a/ab/Public_view.jpg")
                .is_none()
        );
        assert!(canonical_upload(&format!("{base}?download=1")).is_none());
        assert!(parse_leads(br#"{"error":{"code":"busy"}}"#).is_err());
    }
}
