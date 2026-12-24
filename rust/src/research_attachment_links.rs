//! Bound public HTML anchor leads, not a DOM rendering, image identity or measurement.
use crate::{
    agent_loop::hash,
    public_research_mcp::{CatalogPublicAuthority, ResearchAuthority},
    public_source_acquisition::{decode_entities, prepare_source_acquisition, tag_end},
    source_receipt::{verify_supplied_bytes, ByteCheck, SourceReceipt},
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).expect("JSON")
}
#[derive(Debug)]
struct Anchor {
    href: String,
    text: String,
    span: [usize; 2],
}
fn anchors_with_relative(raw: &[u8], allow_root_relative: bool) -> Result<Vec<Anchor>> {
    if raw.is_empty() || raw.len() > 2 * 1024 * 1024 {
        return Err(bad("publication HTML cap"));
    }
    let s = std::str::from_utf8(raw).map_err(|_| bad("publication HTML UTF8"))?;
    let lower = s.to_ascii_lowercase();
    let b = raw;
    let re =
        Regex::new(r#"\s*([A-Za-z_:][\w.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?"#)
            .expect("fixed attribute syntax");
    let mut pos = 0usize;
    let mut active: Option<Anchor> = None;
    let mut rows = vec![];
    while pos < b.len() {
        let end = s[pos..].find('<').map(|i| pos + i).unwrap_or(b.len());
        if let Some(a) = active.as_mut() {
            if end > pos {
                a.text.push_str(&decode_entities(&s[pos..end]));
                if a.text.len() > 8192 {
                    return Err(bad("anchor text cap"));
                }
            }
        }
        if end == b.len() {
            break;
        }
        if s[end..].starts_with("<!--") {
            pos = s[end + 4..]
                .find("-->")
                .map(|i| end + 4 + i + 3)
                .ok_or_else(|| bad("unclosed HTML comment"))?;
            continue;
        }
        let close = tag_end(b, end + 1).ok_or_else(|| bad("oversized or unclosed HTML tag"))?;
        let inside = s[end + 1..close].trim_start();
        let closing = inside.starts_with('/');
        let name = inside
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        pos = close + 1;
        if !closing
            && matches!(
                name.as_str(),
                "script" | "style" | "noscript" | "template" | "svg"
            )
        {
            let closing_tag = format!("</{name}");
            let i = lower[pos..]
                .find(&closing_tag)
                .map(|n| pos + n)
                .ok_or_else(|| bad("unclosed skipped HTML element"))?;
            pos = tag_end(b, i + 1).ok_or_else(|| bad("invalid skipped element"))? + 1;
            continue;
        }
        if name == "a" {
            if closing {
                if let Some(mut a) = active.take() {
                    a.text = a.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !a.text.is_empty() {
                        rows.push(a);
                    }
                }
            } else {
                // Malformed nested links do not provide ranked evidence.
                active = None;
                let t = s[end + 1..close].to_ascii_lowercase();
                if t.contains("aria-hidden=\"true\"")
                    || t.contains("aria-hidden='true'")
                    || t.contains("display:none")
                    || t.contains(" hidden")
                {
                    continue;
                }
                let attr = &s[end + 1..close];
                let Some(start) = attr.find(char::is_whitespace) else {
                    continue;
                };
                let mut at = start;
                let mut href = None;
                let mut invalid = false;
                while !attr[at..].trim().is_empty() && attr[at..].trim() != "/" {
                    let Some(cap) = re.captures_at(attr, at) else {
                        invalid = true;
                        break;
                    };
                    let all = cap.get(0).unwrap();
                    if all.start() != at || all.end() == at {
                        invalid = true;
                        break;
                    }
                    if cap[1].eq_ignore_ascii_case("href") {
                        if href.is_some() {
                            invalid = true;
                            break;
                        }
                        href = cap.get(2).or_else(|| cap.get(3));
                        if href.is_none() {
                            invalid = true;
                            break;
                        }
                    }
                    at = all.end();
                }
                if invalid {
                    continue;
                }
                let Some(m) = href else {
                    continue;
                };
                let url = m.as_str();
                if url.len() > 2048
                    || !url.is_ascii()
                    || url.contains('&')
                    || !(url.starts_with("https://")
                        || (allow_root_relative && url.starts_with('/') && !url.starts_with("//")))
                {
                    continue;
                }
                active = Some(Anchor {
                    href: url.to_owned(),
                    text: String::new(),
                    span: [end + 1 + m.start(), end + 1 + m.end()],
                });
            }
        } else if let Some(a) = active.as_mut() {
            if name == "br" {
                a.text.push(' ');
            }
        }
        if rows.len() > 4096 {
            return Err(bad("publication anchor budget"));
        }
    }
    Ok(rows)
}

// A label is only an unverified publication-declared candidate; not perception.
fn declared_hints(label: &str) -> (&'static str, &'static str) {
    let text = label.to_lowercase();
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .collect::<BTreeSet<_>>();
    let has = |terms: &[&str]| terms.iter().any(|t| words.contains(t));
    let role = if has(&["photo", "photograph", "photography", "photographie", "照片"])
        && !has(&["drawing", "dessin", "plan", "render", "rendu", "图纸"])
    {
        "photo_candidate"
    } else if has(&[
        "drawing",
        "dessin",
        "plan",
        "section",
        "coupe",
        "elevation",
        "élévation",
        "图纸",
    ]) {
        "drawing_or_plan_candidate"
    } else if has(&[
        "report",
        "document",
        "rapport",
        "management",
        "gestion",
        "报告",
    ]) {
        "document_candidate"
    } else {
        "unknown"
    };
    let mut views = vec![];
    for (v, ts) in [
        ("east", &["east", "est", "东侧"][..]),
        ("west", &["west", "ouest", "西侧"][..]),
        ("north", &["north", "nord", "北侧"][..]),
        ("south", &["south", "sud", "南侧"][..]),
        ("front", &["front", "正面"][..]),
        ("end", &["end", "端面"][..]),
        ("perspective", &["perspective", "透视"][..]),
    ] {
        if has(ts) {
            views.push(v);
        }
    }
    let view = if views.len() == 1 {
        views[0]
    } else {
        "unknown"
    };
    (role, view)
}
/// Extract bounded, same-origin document/media leads from the actual retained
/// HTML of a source admitted by the current research run. A link is not a fact,
/// not building identity, and does not authorize acquisition.
pub(crate) fn attached_source_candidates(receipt: &SourceReceipt, raw: &[u8]) -> Result<Value> {
    use crate::source_receipt::{AcquisitionReceipt, SourceLocation};
    let SourceLocation::PublicHttps { url: parent } = &receipt.source else {
        return Err(bad(
            "public attached source requires retained public parent",
        ));
    };
    if !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="text/html")
        || verify_supplied_bytes(receipt, Some(raw))? != ByteCheck::ByteIdentityMatches
    {
        return Err(bad("attached source parent bytes or media differ"));
    }
    let host = parent
        .strip_prefix("https://")
        .and_then(|s| s.split('/').next())
        .filter(|h| !h.is_empty())
        .ok_or_else(|| bad("attached source parent origin invalid"))?;
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    for a in anchors_with_relative(raw, true)? {
        let absolute = if a.href.starts_with('/') && !a.href.starts_with("//") {
            format!("https://{host}{}", a.href)
        } else {
            a.href.clone()
        };
        if absolute == *parent
            || absolute
                .strip_prefix("https://")
                .and_then(|s| s.split('/').next())
                != Some(host)
            || absolute.contains('#')
            || absolute.contains('?')
            || !seen.insert(absolute.clone())
        {
            continue;
        }
        let Some(request) = CatalogPublicAuthority.bind_source(
            &absolute,
            &format!("attachment-{}", &hash(absolute.as_bytes())[..16]),
        ) else {
            continue;
        };
        if !matches!(request["media"].as_str(), Some("pdf" | "jpeg" | "png"))
            || prepare_source_acquisition(&bytes(&request)).is_err()
        {
            continue;
        }
        let text = a
            .text
            .chars()
            .filter(|c| !c.is_control())
            .take(160)
            .collect::<String>();
        let (role, view) = declared_hints(&text);
        rows.push(json!({"exact_url":absolute,"original_href":a.href,"href_byte_span":a.span,"anchor_text":text,"media":request["media"],"declared_role_hint":role,"declared_view_hint":view,"candidate_only":true,"identity_verified":false,"rights_verified":false,"measurement_verified":false}));
        if rows.len() == 12 {
            break;
        }
    }
    Ok(
        json!({"schema":"tomoai.same-origin-attachment-candidates/1","parent_sha256":hash(raw),"parent_source_id":receipt.source_id,"leads":rows,"candidate_only":true,"identity_verified":false,"rights_verified":false,"actual_network_calls":0,"execution_authorized":false}),
    )
}
