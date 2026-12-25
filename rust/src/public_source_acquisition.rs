//! Operator-only bounded primary-source acquisition and local HTML paragraph
//! extraction. A fixed public-origin catalog, exact disclosure approval,
//! pinned host transport and no redirects. No recursive fetch, arbitrary
//! URLs from models, credential handling, or source instructions executed.
use crate::{
    request::strict_json_bounded,
    source_receipt::{
        validate_derivation_receipt, validate_source_receipt, AcquisitionReceipt,
        DerivationReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
pub const MAX_ACQUISITION_INPUT: usize = 32 * 1024;
const MAX_HTML: usize = 2 * 1024 * 1024;
const MAX_PDF: usize = 16 * 1024 * 1024;
pub(crate) const MAX_JPEG: usize = 4 * 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Origin {
    DocomomoFrance,
    Zenodo,
    LibraryOfCongress,
    UpvRepository,
    UpvEditorial,
    FrenchCultureRegistry,
    UnescoWorldHeritage,
    ArchDaily,
    Structurae,
    ArchDailyImages,
    WikimediaCommonsImages,
    FlickrOpenverseImages,
    WikipediaZh,
    WikipediaEn,
    WikipediaFr,
    WikipediaNl,
    WikipediaDe,
    WikipediaEs,
}
impl Origin {
    fn wikipedia(self) -> bool {
        matches!(
            self,
            Self::WikipediaZh
                | Self::WikipediaEn
                | Self::WikipediaFr
                | Self::WikipediaNl
                | Self::WikipediaDe
                | Self::WikipediaEs
        )
    }
    fn host(self) -> &'static str {
        match self {
            Self::DocomomoFrance => "www.docomomo.fr",
            Self::Zenodo => "zenodo.org",
            Self::LibraryOfCongress => "blogs.loc.gov",
            Self::UpvRepository => "riunet.upv.es",
            Self::UpvEditorial => "gdocu.upv.es",
            Self::FrenchCultureRegistry => "www.pop.culture.gouv.fr",
            Self::UnescoWorldHeritage => "whc.unesco.org",
            Self::ArchDaily => "www.archdaily.com",
            Self::Structurae => "structurae.net",
            Self::ArchDailyImages => "images.adsttc.com",
            Self::WikimediaCommonsImages => "upload.wikimedia.org",
            Self::FlickrOpenverseImages => "live.staticflickr.com",
            Self::WikipediaZh => "zh.wikipedia.org",
            Self::WikipediaEn => "en.wikipedia.org",
            Self::WikipediaFr => "fr.wikipedia.org",
            Self::WikipediaNl => "nl.wikipedia.org",
            Self::WikipediaDe => "de.wikipedia.org",
            Self::WikipediaEs => "es.wikipedia.org",
        }
    }
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Media {
    Html,
    Pdf,
    Jpeg,
    Png,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Extract {
    Paragraphs,
    ParagraphsAndHeadings,
    None,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    origin: Origin,
    url: String,
    source_id: String,
    publisher: String,
    title: String,
    media: Media,
    extraction: Extract,
    rights: RightsStatement,
}
#[derive(Serialize)]
struct Manifest {
    schema: &'static str,
    origin: Origin,
    url: String,
    media: Media,
    max_bytes: usize,
    timeout_seconds: u8,
    extraction: Extract,
    publisher_and_rights_host_declared: bool,
}
/// Flickr documents this exact public photo rendition structure. Never
/// construct a URL or request an original/owner-restricted alternate size.
pub(crate) fn flickr_rendition_photo_id(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://live.staticflickr.com/")?;
    let (server, file) = rest.split_once('/')?;
    let digits = |s: &str, max: usize| {
        !s.is_empty()
            && s.len() <= max
            && s.bytes().all(|c| c.is_ascii_digit())
            && !s.starts_with('0')
    };
    if !digits(server, 6) {
        return None;
    }
    let file = file.strip_suffix(".jpg")?;
    let mut p = file.split('_');
    let id = p.next()?;
    let secret = p.next()?;
    if !digits(id, 20)
        || secret.len() != 10
        || !secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    if p.next()
        .is_some_and(|size| !matches!(size, "s" | "q" | "t" | "m" | "n" | "w" | "z" | "c" | "b"))
        || p.next().is_some()
    {
        return None;
    }
    Some(id)
}
fn strict_url(s: &str, o: Origin) -> bool {
    if o == Origin::FlickrOpenverseImages {
        return flickr_rendition_photo_id(s).is_some();
    }

    if o == Origin::WikimediaCommonsImages
        && crate::commons_image::canonical_upload(s) != Some(s)
        && crate::commons_image::canonical_rendition(s) != Some(s)
    {
        return false;
    }
    if s.len() > 2048
        || !s.is_ascii()
        || s.bytes().any(|b| {
            b.is_ascii_control()
                || b.is_ascii_whitespace()
                || matches!(
                    b,
                    b'\\' | b'<' | b'>' | b'"' | b'\'' | b'@' | b'#' | b'{' | b'}' | b'[' | b']'
                )
        })
    {
        return false;
    }
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = if o == Origin::WikimediaCommonsImages && rest.starts_with("thumb.wikimedia.org/") {
        "thumb.wikimedia.org"
    } else {
        o.host()
    };
    let Some(path) = rest.strip_prefix(host) else {
        return false;
    };
    if !path.starts_with('/') || path.starts_with("//") {
        return false;
    }
    let (plain, query) = path
        .split_once('?')
        .map_or((path, None), |(a, b)| (a, Some(b)));
    if query.is_some()
        && !(o == Origin::Zenodo && query == Some("download=1"))
        && !(o == Origin::UpvEditorial && query == Some("guest=true"))
        && !(o == Origin::ArchDailyImages
            && query.is_some_and(|q| {
                !q.is_empty() && q.len() <= 12 && q.bytes().all(|c| c.is_ascii_digit())
            }))
    {
        return false;
    }
    if o == Origin::Structurae {
        // Ordinary public structure detail pages only; no broad domain crawling,
        // login, search, arbitrary file, or redirect assistance.
        let Some(key) = plain
            .strip_prefix("/structures/")
            .or_else(|| plain.strip_prefix("/en/structures/"))
        else {
            return false;
        };
        let key = key.strip_suffix('/').unwrap_or(key);
        if query.is_some()
            || key.is_empty()
            || key.len() > 600
            || key.contains(['/', ':'])
            || key.to_ascii_lowercase().contains("%3a")
        {
            return false;
        }
    }
    if o.wikipedia()
        && (query.is_some()
            || !plain.strip_prefix("/wiki/").is_some_and(|key| {
                !key.is_empty()
                    && !key.contains(['/', ':'])
                    && !key.to_ascii_lowercase().contains("%3a")
            }))
    {
        return false;
    }
    if plain.split('/').any(|p| p == "." || p == "..") {
        return false;
    }
    let b = plain.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'%' {
            let Some(a) = b.get(i + 1).and_then(|v| (*v as char).to_digit(16)) else {
                return false;
            };
            let Some(d) = b.get(i + 2).and_then(|v| (*v as char).to_digit(16)) else {
                return false;
            };
            let decoded = (a * 16 + d) as u8;
            // Block encoded separators, control characters, path traversal and query syntax.
            if decoded.is_ascii_control()
                || matches!(decoded, b'/' | b'\\' | b'.' | b'?' | b'#' | b'@' | b'%')
            {
                return false;
            }
        }
    }
    true
}
fn prepare_bound(bytes: &[u8], allow_openverse_flickr: bool) -> Result<(Input, Manifest, String)> {
    let v = strict_json_bounded(bytes, MAX_ACQUISITION_INPUT)
        .map_err(|_| bad("strict acquisition input"))?;
    if !v.is_object() {
        return Err(bad("named acquisition request"));
    }
    let r: Input = serde_json::from_value(v).map_err(|_| bad("invalid source acquisition"))?;
    if (r.origin == Origin::FlickrOpenverseImages
        && (!allow_openverse_flickr || r.media != Media::Jpeg))
        || (r.origin == Origin::WikimediaCommonsImages
            && !matches!(r.media, Media::Jpeg | Media::Png))
        || r.schema != "tomoai.public-source-acquisition/1"
        || !strict_url(&r.url, r.origin)
        || r.source_id.ends_with("-text")
        || r.media != Media::Html && r.extraction != Extract::None
        || (r.origin.wikipedia() && r.media != Media::Html)
        || (r.origin == Origin::Structurae && r.media != Media::Html)
        || (r.origin == Origin::ArchDaily && r.media != Media::Html)
        || (r.origin == Origin::ArchDailyImages && !matches!(r.media, Media::Jpeg | Media::Png))
    {
        return Err(bad(
            "URL not in approved public source origin or unsupported extraction",
        ));
    }
    // Validate host-declared bibliographic/rights fields without claiming they are true.
    let declaration = SourceReceipt {
        schema: "tomoai.source-receipt/1".into(),
        source_id: r.source_id.clone(),
        publisher: r.publisher.clone(),
        title: r.title.clone(),
        source: SourceLocation::PublicHttps { url: r.url.clone() },
        acquisition: AcquisitionReceipt::CitationOnly {
            consulted_date: "2000-01-01".into(),
        },
        rights: r.rights.clone(),
        claims: vec![],
    };
    validate_source_receipt(&declaration)?;
    // Derivative ID budget.
    if r.source_id.len() > 56 {
        return Err(bad("source id too long"));
    }
    let m = Manifest {
        schema: "tomoai.public-source-acquisition-disclosure/1",
        origin: r.origin,
        url: r.url.clone(),
        media: r.media,
        max_bytes: match r.media {
            Media::Html => MAX_HTML,
            Media::Pdf => MAX_PDF,
            Media::Jpeg | Media::Png => MAX_JPEG,
        },
        timeout_seconds: 60,
        extraction: r.extraction,
        publisher_and_rights_host_declared: true,
    };
    // Also bind local metadata, not sent to the external receiver.
    let digest=sha(&serde_json::to_vec(&json!({"manifest":m,"source_id":r.source_id,"publisher":r.publisher,"title":r.title,"rights":r.rights})).map_err(|_|bad("manifest encoding"))?);
    Ok((r, m, digest))
}
fn prepare_source_acquisition_bound(bytes: &[u8], allow_openverse_flickr: bool) -> Result<Value> {
    let (_, m, d) = prepare_bound(bytes, allow_openverse_flickr)?;
    Ok(
        json!({"schema":"tomoai.public-source-acquisition-prepared/1","disclosure_manifest":m,"disclosure_sha256":d,"operator_approval_required":true,"actual_network_calls":0,"source_rights_not_verified":true,"execution_authorized":false}),
    )
}

pub fn prepare_source_acquisition(bytes: &[u8]) -> Result<Value> {
    prepare_source_acquisition_bound(bytes, false)
}
pub(crate) fn prepare_openverse_source_acquisition(bytes: &[u8]) -> Result<Value> {
    prepare_source_acquisition_bound(bytes, true)
}

fn write(p: &Path, b: &[u8]) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|_| bad("new output file required"))?;
    f.write_all(b)
        .and_then(|_| f.sync_all())
        .map_err(|_| bad("source write failure"))
}
fn save(p: &Path, v: &impl Serialize) -> Result<()> {
    write(
        p,
        &serde_json::to_vec(v).map_err(|_| bad("source receipt encoding"))?,
    )
}
pub(crate) fn utc_date(now: SystemTime) -> Result<String> {
    let mut days = now
        .duration_since(UNIX_EPOCH)
        .map_err(|_| bad("host clock before epoch"))?
        .as_secs()
        / 86400;
    let leap = |y: u64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let mut y = 1970;
    loop {
        let n = if leap(y) { 366 } else { 365 };
        if days < n {
            break;
        }
        days -= n;
        y += 1;
        if y > 2200 {
            return Err(bad("host clock date range"));
        }
    }
    let month = [
        31,
        if leap(y) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    for (i, n) in month.into_iter().enumerate() {
        if days < n {
            return Ok(format!("{y:04}-{:02}-{:02}", i + 1, days + 1));
        }
        days -= n;
    }
    Err(bad("host date conversion"))
}
pub(crate) fn decode_entities(s: &str) -> String {
    let mut out = String::new();
    let mut pos = 0;
    while let Some(i) = s[pos..].find('&') {
        let i = pos + i;
        out.push_str(&s[pos..i]);
        let rest = &s[i + 1..];
        if let Some(j) = rest.find(';').filter(|j| *j <= 16) {
            let name = &rest[..j];
            let value = if let Some(x) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"))
            {
                u32::from_str_radix(x, 16).ok().and_then(char::from_u32)
            } else if let Some(x) = name.strip_prefix('#') {
                x.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "rsquo" => Some('’'),
                    "lsquo" => Some('‘'),
                    "rdquo" => Some('”'),
                    "ldquo" => Some('“'),
                    "ndash" => Some('–'),
                    "mdash" => Some('—'),
                    "hellip" => Some('…'),
                    "eacute" => Some('é'),
                    "egrave" => Some('è'),
                    "agrave" => Some('à'),
                    _ => None,
                }
            };
            if let Some(c) = value {
                if !c.is_control() {
                    out.push(c)
                } else {
                    out.push(' ')
                };
                pos = i + j + 2;
                continue;
            }
        }
        out.push('&');
        pos = i + 1;
    }
    out.push_str(&s[pos..]);
    out
}
pub(crate) fn tag_end(b: &[u8], start: usize) -> Option<usize> {
    let mut quote = None;
    for (i, &c) in b.iter().enumerate().skip(start) {
        if i - start > 65536 {
            return None;
        }
        match (quote, c) {
            (Some(q), x) if x == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(c),
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}
fn flush(buf: &mut String, blocks: &mut Vec<String>) {
    let t = buf.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() {
        blocks.push(t)
    }
    buf.clear();
}
/// Bounded lexical paragraph/heading extraction, not browser DOM or semantic
/// truth. Scripts/styles/comments never become text; malformed structure fails.
pub fn extract_html_text(raw: &[u8], headings: bool) -> Result<String> {
    if raw.is_empty() || raw.len() > MAX_HTML {
        return Err(bad("HTML byte cap"));
    }
    let text = std::str::from_utf8(raw).map_err(|_| bad("UTF-8 HTML required"))?;
    let lower = text.to_ascii_lowercase();
    let b = text.as_bytes();
    let mut pos = 0;
    let mut active: Option<String> = None;
    let mut buf = String::new();
    let mut blocks = Vec::new();
    while pos < b.len() {
        let end = text[pos..].find('<').map(|i| pos + i).unwrap_or(b.len());
        if active.is_some() && end > pos {
            buf.push_str(&decode_entities(&text[pos..end]));
        }
        if end == b.len() {
            break;
        }
        if text[end..].starts_with("<!--") {
            pos = text[end + 4..]
                .find("-->")
                .map(|i| end + 4 + i + 3)
                .ok_or_else(|| bad("unclosed HTML comment"))?;
            continue;
        }
        let close = tag_end(b, end + 1).ok_or_else(|| bad("unclosed or oversized HTML tag"))?;
        let inside = text[end + 1..close].trim_start();
        let closing = inside.starts_with('/');
        let name = inside
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        pos = close + 1;
        if !closing && matches!(name.as_str(), "script" | "style" | "noscript") {
            let closing_tag = format!("</{name}");
            let i = lower[pos..]
                .find(&closing_tag)
                .map(|i| pos + i)
                .ok_or_else(|| bad("unclosed skipped HTML element"))?;
            pos = tag_end(b, i + 1).ok_or_else(|| bad("invalid skipped HTML element"))? + 1;
            continue;
        }
        let block = name == "p" || (headings && matches!(name.as_str(), "h1" | "h2" | "h3" | "h4"));
        if block {
            if closing {
                if active.as_deref() == Some(&name) {
                    flush(&mut buf, &mut blocks);
                    active = None
                }
            } else {
                if active.is_some() {
                    flush(&mut buf, &mut blocks)
                }
                active = Some(name);
            }
        } else if matches!(name.as_str(), "br" | "li") && active.is_some() {
            buf.push(' ');
        }
        if blocks.len() > 4096 || buf.len() > 512 * 1024 {
            return Err(bad("HTML text extraction cap"));
        }
    }
    if active.is_some() {
        return Err(bad("unfinished HTML text block"));
    }
    let out = blocks.join("\n");
    if out.is_empty() || out.len() > 512 * 1024 {
        return Err(bad("no bounded visible HTML paragraphs"));
    }
    Ok(out)
}
/// curl's bounded write-out trailer is separate from the retained body.
fn source_transport_trailer(output: &[u8]) -> Option<(usize, u16, &str)> {
    const MARK: &[u8] = b"\nTOMOAI_HTTP:";
    const MEDIA: &[u8] = b"\nTOMOAI_MEDIA:";
    let at = output.windows(MARK.len()).rposition(|w| w == MARK)?;
    let tail = &output[at + MARK.len()..];
    let digits = tail.get(..3)?;
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let status = std::str::from_utf8(digits).ok()?.parse().ok()?;
    let media = std::str::from_utf8(tail.get(3..)?.strip_prefix(MEDIA)?).ok()?;
    Some((at, status, media))
}
fn source_transport_diagnostic(output: &[u8], success: bool, exit_code: Option<i32>) -> Value {
    let trailer = source_transport_trailer(output);
    let status = trailer.map(|t| t.1).filter(|n| (100..=599).contains(n));
    // Only the media-type token, not arbitrary response headers or body.
    let media = trailer
        .map(|t| t.2.split(';').next().unwrap_or("").trim())
        .filter(|m| {
            !m.is_empty()
                && m.len() <= 96
                && m.bytes().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'+' | b'.' | b'_')
                })
        });
    let kind = match (status, success) {
        (Some(n), _) if n != 200 => "http_non_success",
        (_, false) => "transport_error",
        (Some(200), true) => "http_200",
        _ => "missing_or_invalid_trailer",
    };
    json!({"transport_exit_code":exit_code,"http_status":status,"response_media_type":media,
        "transport_diagnostic":kind})
}
fn run_source_acquisition_bound(
    bytes: &[u8],
    curl: &Path,
    curl_sha: &str,
    approved_sha: &str,
    output: &Path,
    allow_openverse_flickr: bool,
) -> Result<Value> {
    let (r, m, d) = prepare_bound(bytes, allow_openverse_flickr)?;
    if approved_sha != d {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact public source manifest not approved",
        ));
    }
    if !curl.is_absolute() || !output.is_absolute() {
        return Err(bad(
            "absolute trusted tool and fresh output directory required",
        ));
    }
    let canonical = fs::canonicalize(curl).map_err(|_| bad("curl unavailable"))?;
    let meta = fs::metadata(&canonical).map_err(|_| bad("curl metadata"))?;
    if !meta.is_file()
        || meta.len() > 64 * 1024 * 1024
        || sha(&fs::read(&canonical).map_err(|_| bad("curl binary read"))?) != curl_sha
    {
        return Err(bad("pinned curl binary mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("new source acquisition directory required"))?;
    let dir = fs::canonicalize(output).map_err(|_| bad("source directory"))?;
    save(
        &dir.join("disclosure.json"),
        &json!({"manifest":m,"disclosure_sha256":d}),
    )?;
    let t = Instant::now();
    let mut command = Command::new(&canonical);
    configure_research_process(&mut command, true, |name| std::env::var_os(name));
    let mut child = command
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "60",
            "--connect-timeout",
            "10",
            "--proto",
            "=https",
            "--globoff",
            "--max-redirs",
            "0",
            "--max-filesize",
        ])
        .arg(m.max_bytes.to_string())
        .args([
            "--user-agent",
            "TOMOAI-Research/0.1 (https://github.com/mikidaren/TOMOAI)",
            "--write-out",
            "\nTOMOAI_HTTP:%{http_code}\nTOMOAI_MEDIA:%{content_type}",
        ])
        .arg(&m.url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| bad("source transport start failed"))?;
    let mut output_buf = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or_else(|| bad("source stdout unavailable"))?
        .take((m.max_bytes + 512) as u64)
        .read_to_end(&mut output_buf);
    if read.is_err() || output_buf.len() > m.max_bytes + 256 {
        let _ = child.kill();
        let _ = child.wait();
        let report = json!({"state":"source_response_budget_or_read_failure","transport_attempts":1,"verified_http_successes":0,"retry_allowed":false});
        save(&dir.join("receipt.json"), &report)?;
        return Ok(report);
    }
    let status = child.wait().map_err(|_| bad("source transport status"))?;
    let trailer = source_transport_trailer(&output_buf);
    let diagnostic = source_transport_diagnostic(&output_buf, status.success(), status.code());
    if !status.success() || !trailer.is_some_and(|(_, code, _)| code == 200) {
        let mut report = json!({"state":"source_failed_or_unknown_no_replay","transport_attempts":1,"verified_http_successes":0,"elapsed_ms":t.elapsed().as_millis(),"retry_allowed":false});
        report
            .as_object_mut()
            .unwrap()
            .extend(diagnostic.as_object().unwrap().clone());
        save(&dir.join("receipt.json"), &report)?;
        return Ok(report);
    }
    let (at, _, ct) = trailer.unwrap();
    let media = ct.split(';').next().unwrap_or("").trim();
    let body = &output_buf[..at];
    if body.is_empty()
        || body.len() > m.max_bytes
        || match r.media {
            Media::Html => media != "text/html",
            Media::Pdf => media != "application/pdf" || !body.starts_with(b"%PDF-"),
            Media::Png => {
                media != "image/png"
                    || !body.starts_with(b"\x89PNG\r\n\x1a\n")
                    || !body.ends_with(b"IEND\xaeB\x60\x82")
            }
            Media::Jpeg => {
                media != "image/jpeg"
                    || !body.starts_with(&[0xff, 0xd8])
                    || !body.ends_with(&[0xff, 0xd9])
            }
        }
    {
        let mut report = json!({"state":"source_media_or_size_refused","transport_attempts":1,"verified_http_successes":1,"response_sha256":sha(body),"response_bytes":body.len(),"retry_allowed":false});
        report
            .as_object_mut()
            .unwrap()
            .extend(diagnostic.as_object().unwrap().clone());
        save(&dir.join("receipt.json"), &report)?;
        return Ok(report);
    }
    let acq = utc_date(SystemTime::now())?;
    let receipt = SourceReceipt {
        schema: "tomoai.source-receipt/1".into(),
        source_id: r.source_id.clone(),
        publisher: r.publisher.clone(),
        title: r.title.clone(),
        source: SourceLocation::PublicHttps { url: r.url.clone() },
        acquisition: AcquisitionReceipt::Bytes {
            acquired_utc: acq.clone(),
            media_type: media.into(),
            bytes: body.len() as u64,
            sha256: sha(body),
            retention: Retention::AvailableForLocalRecheck,
        },
        rights: r.rights.clone(),
        claims: vec![],
    };
    validate_source_receipt(&receipt)?;
    write(&dir.join("source.bin"), body)?;
    save(&dir.join("source-receipt.json"), &receipt)?;
    let mut derived = None;
    let mut extraction_state = "not_requested";
    if r.media == Media::Html && r.extraction != Extract::None {
        match extract_html_text(body, r.extraction == Extract::ParagraphsAndHeadings) {
            Ok(text) => {
                let id = format!("{}-text", r.source_id);
                let derived_receipt = SourceReceipt {
                    schema: "tomoai.source-receipt/1".into(),
                    source_id: id.clone(),
                    publisher: r.publisher,
                    title: format!("{} — extracted layout text", r.title),
                    source: SourceLocation::HostLocalRef {
                        reference: id.clone(),
                    },
                    acquisition: AcquisitionReceipt::Bytes {
                        acquired_utc: acq,
                        media_type: "text/plain".into(),
                        bytes: text.len() as u64,
                        sha256: sha(text.as_bytes()),
                        retention: Retention::AvailableForLocalRecheck,
                    },
                    rights: r.rights,
                    claims: vec![],
                };
                validate_source_receipt(&derived_receipt)?;
                let derivation = DerivationReceipt {
                    schema: "tomoai.derivation-receipt/1".into(),
                    parent_source_id: receipt.source_id.clone(),
                    parent_sha256: sha(body),
                    output_sha256: sha(text.as_bytes()),
                    tool_version: "TOMOAI bounded lexical HTML extraction/1".into(),
                    operation: if r.extraction == Extract::ParagraphsAndHeadings {
                        "Visible lexical p and h1-h4 text with whitespace normalized; skip script/style/comments".into()
                    } else {
                        "Visible lexical p text with whitespace normalized; skip script/style/comments".into()
                    },
                    disposition_ref: id,
                    error_bound_ref: None,
                };
                validate_derivation_receipt(&derivation, &receipt)?;
                write(&dir.join("derived-text.txt"), text.as_bytes())?;
                save(&dir.join("derived-text-receipt.json"), &derived_receipt)?;
                save(&dir.join("derivation-receipt.json"), &derivation)?;
                derived = Some(
                    json!({"bytes":text.len(),"sha256":sha(text.as_bytes()),"source_receipt":"derived-text-receipt.json","derivation_receipt":"derivation-receipt.json"}),
                );
                extraction_state = "bounded_lexical_text_derived";
            }
            Err(_) => extraction_state = "html_text_extraction_refused_original_retained",
        }
    } else if r.media == Media::Pdf {
        extraction_state = "needs_approved_local_pdf_extraction"
    } else if matches!(r.media, Media::Jpeg | Media::Png) {
        extraction_state = "needs_bounded_local_image_decode"
    }
    let report = json!({"schema":"tomoai.public-source-acquisition-report/1","state":"source_bytes_acquired","disclosure_sha256":d,"source_receipt":receipt,"raw_file":"source.bin","derived":derived,"extraction_state":extraction_state,"transport_attempts":1,"verified_http_successes":1,"http_status":200,"elapsed_ms":t.elapsed().as_millis(),"source_authority_and_rights_not_verified":true,"no_recursive_fetch":true,"actual_model_calls":0,"execution_authorized":false,"retry_allowed":false});
    save(&dir.join("receipt.json"), &report)?;
    Ok(report)
}
pub fn run_source_acquisition(
    bytes: &[u8],
    curl: &Path,
    curl_sha: &str,
    approved_sha: &str,
    output: &Path,
) -> Result<Value> {
    run_source_acquisition_bound(bytes, curl, curl_sha, approved_sha, output, false)
}
pub(crate) fn run_openverse_source_acquisition(
    bytes: &[u8],
    curl: &Path,
    curl_sha: &str,
    approved_sha: &str,
    output: &Path,
) -> Result<Value> {
    run_source_acquisition_bound(bytes, curl, curl_sha, approved_sha, output, true)
}
#[cfg(test)]
mod tests {
    #[test]
    fn ordinary_structurae_structure_detail_profile_is_html_only() {
        let mut req = json!({"schema":"tomoai.public-source-acquisition/1","origin":"structurae",
            "url":"https://structurae.net/structures/12345678","source_id":"research-source-9","publisher":"structurae.net",
            "title":"Returned structure page","media":"html","extraction":"paragraphs_and_headings","rights":{"kind":"unknown"}});
        let prepare = |v: &Value| prepare_source_acquisition(&serde_json::to_vec(v).unwrap());
        let p = prepare(&req).unwrap();
        assert_eq!(p["actual_network_calls"], 0);
        assert_eq!(p["source_rights_not_verified"], true);
        assert_eq!(p["execution_authorized"], false);
        req["url"] = json!("https://structurae.net/en/structures/example-public-structure");
        assert!(prepare(&req).is_ok());
        for url in [
            "http://structurae.net/structures/12345678",
            "https://structurae.net.evil.example/structures/12345678",
            "https://structurae.net/login",
            "https://structurae.net/en/search?q=building",
            "https://structurae.net/structures/",
            "https://structurae.net/structures/example/detail",
            "https://structurae.net/structures/example?token=x",
            "https://structurae.net/structures/%2e%2e",
            "https://structurae.net/structures/example%3Anamespace",
        ] {
            req["url"] = json!(url);
            assert!(prepare(&req).is_err(), "{url}");
        }
        req["url"] = json!("https://structurae.net/structures/example");
        req["media"] = json!("pdf");
        req["extraction"] = json!("none");
        assert!(prepare(&req).is_err());
    }
    #[test]
    fn ordinary_wiki_html_uses_fixed_language_and_article_shape_only() {
        let mut req = json!({"schema":"tomoai.public-source-acquisition/1","origin":"wikipedia_fr",
            "url":"https://fr.wikipedia.org/wiki/Un_ouvrage_public","source_id":"research-source-64",
            "publisher":"fr.wikipedia.org","title":"Public secondary reference", "media":"html",
            "extraction":"paragraphs_and_headings","rights":{"kind":"unknown"}});
        let prepare = |v: &Value| prepare_source_acquisition(&serde_json::to_vec(v).unwrap());
        let good = prepare(&req).unwrap();
        assert_eq!(good["actual_network_calls"], 0);
        assert_eq!(good["execution_authorized"], false);
        for url in [
            "https://fr.wikipedia.org.evil.example/wiki/Fixture",
            "https://en.wikipedia.org/wiki/Fixture",
            "https://fr.wikipedia.org/w/index.php?title=Fixture",
            "https://fr.wikipedia.org/wiki/File:Fixture",
            "https://fr.wikipedia.org/wiki/Fichier%3AFixture",
            "https://fr.wikipedia.org/wiki/Fixture/extra",
            "https://fr.wikipedia.org/wiki/Fixture?x=1",
            "https://fr.wikipedia.org/wiki/%2f",
        ] {
            req["url"] = json!(url);
            assert!(prepare(&req).is_err(), "{url}");
        }
        req["url"] = json!("https://fr.wikipedia.org/wiki/Un_ouvrage_public");
        req["media"] = json!("pdf");
        req["extraction"] = json!("none");
        assert!(prepare(&req).is_err());
    }

    use super::*;
    fn request() -> Value {
        json!({"schema":"tomoai.public-source-acquisition/1","origin":"library_of_congress","url":"https://blogs.loc.gov/law/2019/01/test/","source_id":"test-source","publisher":"Fixture","title":"Fixture","media":"html","extraction":"paragraphs","rights":{"kind":"unknown"}})
    }
    #[test]
    fn general_institution_accepts_distinct_returned_project_paths_only() {
        let mut q = request();
        q["origin"] = json!("unesco_world_heritage");
        for url in [
            "https://whc.unesco.org/en/list/101/",
            "https://whc.unesco.org/en/list/202/",
        ] {
            q["url"] = json!(url);
            let r = prepare_source_acquisition(q.to_string().as_bytes()).unwrap();
            assert_eq!(r["disclosure_manifest"]["url"], url);
            assert_eq!(r["actual_network_calls"], 0);
        }
        q["url"] = json!("https://unselected.example/project/");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_err());
    }
    #[test]
    fn bounded_public_editorial_pdf_scope_is_strict() {
        let mut q = request();
        q["origin"] = json!("upv_editorial");
        q["media"] = json!("pdf");
        q["extraction"] = json!("none");
        q["url"] = json!("https://gdocu.upv.es/public/study.pdf?guest=true");
        let out = prepare_source_acquisition(q.to_string().as_bytes()).unwrap();
        assert_eq!(out["disclosure_manifest"]["max_bytes"], 16 * 1024 * 1024);
        q["url"] = json!("https://gdocu.upv.es/public/study.pdf?guest=true&other=1");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_err());
        q["url"] = json!("https://unapproved.invalid/study.pdf?guest=true");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_err());
    }
    #[test]
    fn fixed_catalog_blocks_other_destinations_queries_and_redirect_like_paths() {
        let v = prepare_source_acquisition(request().to_string().as_bytes()).unwrap();
        assert_eq!(
            v["disclosure_manifest"]["url"],
            "https://blogs.loc.gov/law/2019/01/test/"
        );
        assert_eq!(v["actual_network_calls"], 0);
        for url in [
            "http://blogs.loc.gov/test",
            "https://blogs.loc.gov.evil.test/test",
            "https://blogs.loc.gov:444/test",
            "https://blogs.loc.gov@evil.test/test",
            "https://blogs.loc.gov/%2e%2e/",
            "https://blogs.loc.gov/%2fsecret",
            "https://blogs.loc.gov/?token=123",
            "https://127.0.0.1/",
            "https://blogs.loc.gov//evil.test",
            "https://blogs.loc.gov/a#fragment",
        ] {
            let mut p = request();
            p["url"] = json!(url);
            assert!(
                prepare_source_acquisition(p.to_string().as_bytes()).is_err(),
                "{url}"
            );
        }
    }
    #[test]
    fn bounded_architecture_gallery_and_image_hosts_are_distinct() {
        let mut q = request();
        q["origin"] = json!("arch_daily");
        q["url"] = json!("https://www.archdaily.com/12345/sample-gallery");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_ok());
        q["origin"] = json!("arch_daily_images");
        q["url"] = json!("https://images.adsttc.com/media/images/example.jpg");
        q["media"] = json!("jpeg");
        q["extraction"] = json!("none");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_ok());
        q["url"] = json!("https://images.adsttc.com/media/images/example.png");
        q["media"] = json!("png");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_ok());
        q["url"] = json!("https://images.adsttc.com.evil.test/media/example.png");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_err());
        q["url"] = json!("https://www.archdaily.com/12345/plan");
        q["origin"] = json!("arch_daily");
        assert!(prepare_source_acquisition(q.to_string().as_bytes()).is_err());
    }
    #[test]
    fn visible_lexical_paragraphs_skip_scripts_comments_and_decode_entities() {
        let html=br#"<html><head><style>.p{}</style><script>fake <p>900 m long</p></script></head><body><!-- <p>888 m high</p> --><h2>Building</h2><p>A&nbsp;<b>room</b> &amp; &#xE9; 12 m long.</p><p title=">">Floor<br>two.</p><noscript><p>fake</p></noscript></body></html>"#;
        assert_eq!(
            extract_html_text(html, false).unwrap(),
            "A room & é 12 m long.\nFloor two."
        );
        assert_eq!(
            extract_html_text(html, true).unwrap(),
            "Building\nA room & é 12 m long.\nFloor two."
        );
        assert!(extract_html_text(b"<p>open", false).is_err());
        assert!(extract_html_text(b"<script>unfinished<p>x</p>", false).is_err());
        assert!(extract_html_text(b"<p title='bad>x</p>", false).is_err());
    }
    #[test]
    fn source_transport_diagnostics_distinguish_http_and_missing_status() {
        for (out, success, exit, code, kind) in [
            (
                &b"Redirect\nTOMOAI_HTTP:302\nTOMOAI_MEDIA:text/html; charset=utf-8"[..],
                true,
                Some(0),
                Some(302),
                "http_non_success",
            ),
            (
                &b"\nTOMOAI_HTTP:404\nTOMOAI_MEDIA:text/html"[..],
                false,
                Some(22),
                Some(404),
                "http_non_success",
            ),
            (
                &b"\nTOMOAI_HTTP:000\nTOMOAI_MEDIA:"[..],
                false,
                Some(6),
                None,
                "transport_error",
            ),
            (
                &b"unrecognized output"[..],
                true,
                Some(0),
                None,
                "missing_or_invalid_trailer",
            ),
            (
                &b"partial\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:text/html"[..],
                false,
                Some(18),
                Some(200),
                "transport_error",
            ),
        ] {
            let d = source_transport_diagnostic(out, success, exit);
            assert_eq!(d["http_status"], json!(code));
            assert_eq!(d["transport_exit_code"], json!(exit));
            assert_eq!(d["transport_diagnostic"], kind);
        }
    }

    #[test]
    #[ignore = "requires explicit pinned local curl; localhost HTTP fixture only"]
    fn actual_local_curl_redirect_and_http_error_trailers() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::path::PathBuf;
        let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
        assert!(curl.is_absolute());
        assert_eq!(
            sha(&fs::read(&curl).unwrap()),
            std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap()
        );
        for (code, reason, exit) in [(302, "Found", 0), (404, "Not Found", 22)] {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = socket.local_addr().unwrap().port();
            socket.set_nonblocking(true).unwrap();
            let server = std::thread::spawn(move || {
                let start = Instant::now();
                let (mut stream, _) = loop {
                    match socket.accept() {
                        Ok(pair) => break pair,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < std::time::Duration::from_secs(6) =>
                        {
                            std::thread::sleep(std::time::Duration::from_millis(10))
                        }
                        Err(e) => panic!("local fixture accept: {e}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim_end(), "GET /fixture HTTP/1.1");
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                drop(reader);
                write!(stream,"HTTP/1.1 {code} {reason}\r\nLocation: http://127.0.0.1:{port}/not-requested\r\nContent-Type: text/html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            });
            // Test-only HTTP loopback; production remains fixed HTTPS and no redirects.
            let mut cmd = Command::new(&curl);
            configure_research_process(&mut cmd, false, |key| std::env::var_os(key));
            let out = cmd
                .args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--max-redirs",
                    "0",
                    "--max-time",
                    "5",
                    "--noproxy",
                    "*",
                    "--write-out",
                    "\nTOMOAI_HTTP:%{http_code}\nTOMOAI_MEDIA:%{content_type}",
                ])
                .arg(format!("http://127.0.0.1:{port}/fixture"))
                .output()
                .unwrap();
            server.join().unwrap();
            assert_eq!(out.status.code(), Some(exit));
            let d =
                source_transport_diagnostic(&out.stdout, out.status.success(), out.status.code());
            assert_eq!(d["http_status"], code);
            assert_eq!(d["response_media_type"], "text/html");
            assert_eq!(d["transport_exit_code"], exit);
            assert_eq!(d["transport_diagnostic"], "http_non_success");
        }
    }

    // Real local carrier subprocess, deliberately a shell fixture: emits the
    // exact curl write-out format without contacting the disclosed HTTPS URL.
    #[cfg(unix)]
    #[test]
    fn local_source_carrier_failure_retains_receipt_without_source_bytes() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "tomoai-source-diagnostic-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let req = request().to_string();
        let prep = prepare_source_acquisition(req.as_bytes()).unwrap();
        for (code, exit) in [(302, 0), (404, 22)] {
            let carrier = root.join(format!("carrier-{code}"));
            let script = format!(
                "#!/bin/sh\nprintf '\nTOMOAI_HTTP:{code}\nTOMOAI_MEDIA:text/html'\nexit {exit}\n"
            );
            fs::write(&carrier, script.as_bytes()).unwrap();
            fs::set_permissions(&carrier, fs::Permissions::from_mode(0o700)).unwrap();
            let out = root.join(format!("out-{code}"));
            let r = run_source_acquisition(
                req.as_bytes(),
                &carrier,
                &sha(script.as_bytes()),
                prep["disclosure_sha256"].as_str().unwrap(),
                &out,
            )
            .unwrap();
            assert_eq!(r["state"], "source_failed_or_unknown_no_replay");
            assert_eq!(r["http_status"], code);
            assert_eq!(r["transport_exit_code"], exit);
            assert_eq!(r["verified_http_successes"], 0);
            assert_eq!(r["retry_allowed"], false);
            assert_eq!(
                serde_json::from_slice::<Value>(&fs::read(out.join("receipt.json")).unwrap())
                    .unwrap(),
                r
            );
            assert!(!out.join("source.bin").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn approval_is_checked_before_any_transport_or_output() {
        let mut p = request();
        p["origin"] = json!("zenodo");
        assert!(prepare_source_acquisition(p.to_string().as_bytes()).is_err());
        let err = run_source_acquisition(
            request().to_string().as_bytes(),
            Path::new("no-tool"),
            "wrong",
            "wrong",
            Path::new("no-dir"),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::WriteNotAuthorized);
    }
    #[test]
    fn utc_date_is_calendar_not_hardcoded_source_date() {
        assert_eq!(utc_date(UNIX_EPOCH).unwrap(), "1970-01-01");
        let days = 365 + 365 + 59;
        assert_eq!(
            utc_date(UNIX_EPOCH + std::time::Duration::from_secs(days * 86400)).unwrap(),
            "1972-02-29"
        );
    }
}

pub(crate) fn bounded_file(path: &Path, cap: usize) -> Result<Vec<u8>> {
    // Fixed artifact name in an operator-selected directory. No path from text,
    // and no symlink indirection to unrelated user files.
    if !fs::symlink_metadata(path)
        .map_err(|_| bad("source artifact absent"))?
        .file_type()
        .is_file()
    {
        return Err(bad("source artifact must be a regular file"));
    }
    let mut b = Vec::new();
    fs::File::open(path)
        .map_err(|_| bad("source artifact read"))?
        .take((cap + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| bad("source artifact read"))?;
    if b.len() > cap {
        return Err(bad("source artifact byte cap"));
    }
    Ok(b)
}
/// Optional operator-only PDF layout tool. It is pinned by actual binary
/// identity, never selected by source/model content. Existing source bytes
/// and receipt are checked before a fixed local subprocess; no network.
pub fn derive_acquired_pdf_text(dir: &Path, pdftotext: &Path, tool_sha: &str) -> Result<Value> {
    use crate::source_receipt::{parse_source_receipt, verify_supplied_bytes};
    if !dir.is_absolute() || !pdftotext.is_absolute() {
        return Err(bad("absolute operator source directory and tool required"));
    }
    let dir = fs::canonicalize(dir).map_err(|_| bad("source directory unavailable"))?;
    let raw = bounded_file(&dir.join("source.bin"), MAX_PDF)?;
    let parent_bytes = bounded_file(&dir.join("source-receipt.json"), 256 * 1024)?;
    let parent = parse_source_receipt(
        std::str::from_utf8(&parent_bytes).map_err(|_| bad("parent receipt UTF-8"))?,
    )?;
    if !matches!(&parent.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="application/pdf")
        || !raw.starts_with(b"%PDF-")
    {
        return Err(bad("source is not a bound PDF"));
    }
    verify_supplied_bytes(&parent, Some(&raw))?;
    for name in [
        "derived-text.txt",
        "derived-text-receipt.json",
        "derivation-receipt.json",
    ] {
        if dir.join(name).exists() {
            return Err(bad("PDF derived output already exists; no clobber"));
        }
    }
    let tool = fs::canonicalize(pdftotext).map_err(|_| bad("PDF text tool unavailable"))?;
    let meta = fs::metadata(&tool).map_err(|_| bad("PDF tool metadata"))?;
    if !meta.is_file()
        || meta.len() > 64 * 1024 * 1024
        || sha(&fs::read(&tool).map_err(|_| bad("PDF tool binary read"))?) != tool_sha
    {
        return Err(bad("pinned PDF text tool mismatch"));
    }
    let mut command = Command::new(&tool);
    configure_research_process(&mut command, false, |name| std::env::var_os(name));
    let mut child = command
        .arg("-layout")
        .arg(dir.join("source.bin"))
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| bad("PDF text extraction transport"))?;
    let stdout = child.stdout.take().ok_or_else(|| bad("PDF tool stdout"))?;
    let (reader_tx, reader_rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let result = stdout.take(512 * 1024 + 1).read_to_end(&mut b).map(|_| b);
        let _ = reader_tx.send(result);
    });
    let start = Instant::now();
    let mut text_result = None;
    let mut status = None;
    loop {
        if text_result.is_none() {
            if let Ok(v) = reader_rx.try_recv() {
                text_result = Some(v)
            }
        }
        if text_result
            .as_ref()
            .is_some_and(|r| r.as_ref().is_err() || r.as_ref().is_ok_and(|b| b.len() > 512 * 1024))
        {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(bad("PDF text output cap/read refused"));
        }
        if status.is_none() {
            status = child.try_wait().map_err(|_| bad("PDF tool status"))?;
        }
        if status.is_some() && text_result.is_some() {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(bad("PDF text extraction timed out; no retry"));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = reader.join();
    if !status.unwrap().success() {
        return Err(bad("PDF text extraction failed"));
    }
    let b = text_result
        .unwrap()
        .map_err(|_| bad("PDF derived text read"))?;
    if b.is_empty() || std::str::from_utf8(&b).is_err() {
        return Err(bad("PDF tool did not produce bounded UTF-8 text"));
    }
    let id = format!("{}-text", parent.source_id);
    let receipt = SourceReceipt {
        schema: "tomoai.source-receipt/1".into(),
        source_id: id.clone(),
        publisher: parent.publisher.clone(),
        title: "Local PDF layout text extraction".into(),
        source: SourceLocation::HostLocalRef {
            reference: id.clone(),
        },
        acquisition: AcquisitionReceipt::Bytes {
            acquired_utc: utc_date(SystemTime::now())?,
            media_type: "text/plain".into(),
            bytes: b.len() as u64,
            sha256: sha(&b),
            retention: Retention::AvailableForLocalRecheck,
        },
        rights: parent.rights.clone(),
        claims: vec![],
    };
    validate_source_receipt(&receipt)?;
    let d = DerivationReceipt {
        schema: "tomoai.derivation-receipt/1".into(),
        parent_source_id: parent.source_id.clone(),
        parent_sha256: sha(&raw),
        output_sha256: sha(&b),
        tool_version: format!("Pinned pdftotext executable SHA256 {tool_sha}"),
        operation: "pdftotext -layout full source PDF, fixed stdout; no numeric/answer filtering"
            .into(),
        disposition_ref: id,
        error_bound_ref: None,
    };
    validate_derivation_receipt(&d, &parent)?;
    write(&dir.join("derived-text.txt"), &b)?;
    save(&dir.join("derived-text-receipt.json"), &receipt)?;
    save(&dir.join("derivation-receipt.json"), &d)?;
    let out = json!({"schema":"tomoai.public-pdf-text-report/1","state":"pdf_layout_text_derived","original_bytes_verified":true,"parent_sha256":sha(&raw),"derived_bytes":b.len(),"derived_text_sha256":sha(&b),"tool_sha256":tool_sha,"elapsed_ms":start.elapsed().as_millis(),"pdf_geometry_or_semantics_verified":false,"actual_network_calls":0,"execution_authorized":false});
    save(&dir.join("pdf-text-report.json"), &out)?;
    Ok(out)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactLedgerInput {
    schema: String,
    subject: String,
    sources: Vec<ArtifactScope>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactScope {
    directory: String,
    epoch: String,
    datum: String,
    decimal_style: String,
}
fn dir_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// Operator-rooted source artifacts, verified parent and child bytes. Builds
/// the numeric ledger from actual receipt files without hand copying text.
pub fn prepare_acquired_ledger(bytes: &[u8], root: &Path) -> Result<Value> {
    use crate::source_receipt::{
        parse_derivation_receipt, parse_source_receipt, verify_supplied_bytes,
    };
    let v = strict_json_bounded(bytes, MAX_ACQUISITION_INPUT)
        .map_err(|_| bad("artifact ledger input"))?;
    if !v.is_object()
        || !v["sources"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named artifact source scopes"));
    }
    let r: ArtifactLedgerInput =
        serde_json::from_value(v).map_err(|_| bad("invalid artifact ledger"))?;
    if r.schema != "tomoai.acquired-reference-ledger/1"
        || !root.is_absolute()
        || r.sources.is_empty()
        || r.sources.len() > 12
    {
        return Err(bad("artifact source root/scope"));
    }
    let root = fs::canonicalize(root).map_err(|_| bad("source root unavailable"))?;
    let mut seen = std::collections::BTreeSet::new();
    let mut inputs = Vec::new();
    for s in r.sources {
        if !dir_name(&s.directory) || !seen.insert(s.directory.clone()) {
            return Err(bad("invalid or duplicate source directory token"));
        }
        let p = root.join(&s.directory);
        if !fs::symlink_metadata(&p)
            .map_err(|_| bad("source directory absent"))?
            .file_type()
            .is_dir()
            || fs::canonicalize(&p).map_err(|_| bad("source directory"))? != p
        {
            return Err(bad("source directory alias/refusal"));
        }
        let parent = String::from_utf8(bounded_file(&p.join("source-receipt.json"), 256 * 1024)?)
            .map_err(|_| bad("parent receipt encoding"))?;
        let derived = String::from_utf8(bounded_file(
            &p.join("derived-text-receipt.json"),
            256 * 1024,
        )?)
        .map_err(|_| bad("derived receipt encoding"))?;
        let deriv = String::from_utf8(bounded_file(
            &p.join("derivation-receipt.json"),
            256 * 1024,
        )?)
        .map_err(|_| bad("derivation receipt encoding"))?;
        let raw = bounded_file(&p.join("source.bin"), MAX_PDF)?;
        let text = String::from_utf8(bounded_file(&p.join("derived-text.txt"), 192 * 1024)?)
            .map_err(|_| bad("derived text UTF-8"))?;
        let pr = parse_source_receipt(&parent)?;
        let dr = parse_source_receipt(&derived)?;
        let d = parse_derivation_receipt(&deriv, &pr)?;
        verify_supplied_bytes(&pr, Some(&raw))?;
        verify_supplied_bytes(&dr, Some(text.as_bytes()))?;
        if d.output_sha256 != sha(text.as_bytes())
            || d.disposition_ref != dr.source_id
            || !matches!(&dr.source, SourceLocation::HostLocalRef{reference} if reference == &dr.source_id)
            || dr.source_id == pr.source_id
        {
            return Err(bad("derivation output identity mismatch"));
        }
        inputs.push(json!({"receipt_json":derived,"text":text,"subject":r.subject,"epoch":s.epoch,"datum":s.datum,"decimal_style":s.decimal_style,"parent_receipt_json":parent,"derivation_receipt_json":deriv}));
    }
    let ledger_input =
        json!({"schema":"tomoai.reference-numeric-ledger/1","subject":r.subject,"sources":inputs})
            .to_string();
    let report = crate::reference_numeric_ledger::review_numeric_ledger(ledger_input.as_bytes())?;
    Ok(
        json!({"schema":"tomoai.acquired-reference-ledger-report/1","state":"source_artifact_ledger_prepared","source_original_and_derived_byte_identity_verified":true,"ledger_input_sha256":sha(ledger_input.as_bytes()),"ledger_input_json":ledger_input,"ledger_report":report,"local_only_contains_source_text":true,"source_scope_and_legal_rights_not_verified":true,"actual_network_calls":0,"execution_authorized":false}),
    )
}

#[cfg(test)]
mod artifact_tests {
    use super::*;
    static ROOT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn reserve_root() -> std::path::PathBuf {
        use std::sync::atomic::Ordering;
        // Windows clock resolution can return identical timestamps for parallel tests.
        // The atomic suffix and create_dir collision retry reserve rather than assume uniqueness.
        for _ in 0..64 {
            let root = std::env::temp_dir().join(format!(
                "tomoai-source-artifact-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                ROOT_SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return root,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("reserve actual source artifact root: {e}"),
            }
        }
        panic!("failed to reserve a fresh source artifact root")
    }
    #[test]
    fn actual_parallel_artifact_roots_are_unique() {
        let tasks: Vec<_> = (0..32).map(|_| std::thread::spawn(reserve_root)).collect();
        let roots: Vec<_> = tasks.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(
            roots
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            32
        );
        for root in roots {
            assert!(root.is_dir());
            fs::remove_dir(root).unwrap();
        }
    }
    fn setup() -> (std::path::PathBuf, Value) {
        let root = reserve_root();
        let dir = root.join("source-a");
        fs::create_dir(&dir).unwrap();
        let raw = b"<p>Building 12 m long and 8 m wide.</p>";
        let text = extract_html_text(raw, false).unwrap();
        let rec = |id: &str, src: SourceLocation, media: &str, bytes: &[u8]| SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: id.into(),
            publisher: "Fixture".into(),
            title: "Fixture".into(),
            source: src,
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-22".into(),
                media_type: media.into(),
                bytes: bytes.len() as u64,
                sha256: sha(bytes),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        let p = rec(
            "source-a",
            SourceLocation::PublicHttps {
                url: "https://blogs.loc.gov/example/".into(),
            },
            "text/html",
            raw,
        );
        let d = rec(
            "source-a-text",
            SourceLocation::HostLocalRef {
                reference: "source-a-text".into(),
            },
            "text/plain",
            text.as_bytes(),
        );
        let deriv = DerivationReceipt {
            schema: "tomoai.derivation-receipt/1".into(),
            parent_source_id: p.source_id.clone(),
            parent_sha256: sha(raw),
            output_sha256: sha(text.as_bytes()),
            tool_version: "fixture".into(),
            operation: "bounded HTML lexical".into(),
            disposition_ref: "source-a-text".into(),
            error_bound_ref: None,
        };
        write(&dir.join("source.bin"), raw).unwrap();
        write(&dir.join("derived-text.txt"), text.as_bytes()).unwrap();
        save(&dir.join("source-receipt.json"), &p).unwrap();
        save(&dir.join("derived-text-receipt.json"), &d).unwrap();
        save(&dir.join("derivation-receipt.json"), &deriv).unwrap();
        (
            root,
            json!({"schema":"tomoai.acquired-reference-ledger/1","subject":"Example","sources":[{"directory":"source-a","epoch":"reported","datum":"nominal","decimal_style":"dot"}]}),
        )
    }
    #[test]
    fn original_and_derived_artifacts_both_checked_before_numeric_review() {
        let (root, p) = setup();
        let v = prepare_acquired_ledger(p.to_string().as_bytes(), &root).unwrap();
        assert_eq!(
            v["source_original_and_derived_byte_identity_verified"],
            true
        );
        let rows = v["ledger_report"]["observations"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["normalized_value"], 12000);
        assert_eq!(rows[1]["normalized_value"], 8000);
        fs::write(root.join("source-a/source.bin"), b"<p>Changed</p>").unwrap();
        assert!(prepare_acquired_ledger(p.to_string().as_bytes(), &root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_directory_traversal_and_tampered_derivative() {
        let (root, mut p) = setup();
        p["sources"][0]["directory"] = json!("../source-a");
        assert!(prepare_acquired_ledger(p.to_string().as_bytes(), &root).is_err());
        p["sources"][0]["directory"] = json!("source-a");
        fs::write(
            root.join("source-a/derived-text.txt"),
            b"Building 99 m long.",
        )
        .unwrap();
        assert!(prepare_acquired_ledger(p.to_string().as_bytes(), &root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

/// Operator admits an already obtained local source, preserving byte identity.
/// No claim that TOMOAI fetched it; source authority and rights remain declared.
pub fn admit_local_source(receipt_json: &[u8], file: &Path, output: &Path) -> Result<Value> {
    use crate::source_receipt::{parse_source_receipt, verify_supplied_bytes};
    if !file.is_absolute() || !output.is_absolute() {
        return Err(bad(
            "absolute operator file and fresh output directory required",
        ));
    }
    let receipt = parse_source_receipt(
        std::str::from_utf8(receipt_json).map_err(|_| bad("source receipt UTF-8"))?,
    )?;
    let media = match &receipt.acquisition {
        AcquisitionReceipt::Bytes { media_type, .. } => media_type.as_str(),
        _ => return Err(bad("local bytes receipt required")),
    };
    let cap = match media {
        "application/pdf" => MAX_PDF,
        "text/html" => MAX_HTML,
        "image/jpeg" => MAX_JPEG,
        _ => return Err(bad("local evidence media unsupported")),
    };
    let bytes = bounded_file(file, cap)?;
    verify_supplied_bytes(&receipt, Some(&bytes))?;
    if media == "application/pdf" && !bytes.starts_with(b"%PDF-") {
        return Err(bad("local PDF signature mismatch"));
    }
    if media == "image/jpeg"
        && (!bytes.starts_with(&[0xff, 0xd8]) || !bytes.ends_with(&[0xff, 0xd9]))
    {
        return Err(bad("local JPEG signature mismatch"));
    }
    fs::create_dir(output).map_err(|_| bad("fresh source directory required"))?;
    write(&output.join("source.bin"), &bytes)?;
    save(&output.join("source-receipt.json"), &receipt)?;
    let report = json!({"schema":"tomoai.local-source-admission-report/1","state":"operator_supplied_source_bytes_admitted","source_receipt":receipt,"original_bytes_identity_verified":true,"source_retrieved_by_this_core":false,"actual_network_calls":0,"source_authority_and_rights_not_verified":true,"execution_authorized":false});
    save(&output.join("receipt.json"), &report)?;
    Ok(report)
}

/// Public research carriers and local PDF parsing do not need any model secret.
pub(crate) fn configure_research_process(
    command: &mut Command,
    network: bool,
    mut get: impl FnMut(&str) -> Option<std::ffi::OsString>,
) {
    const SYSTEM: &[&str] = &[
        "PATH",
        "SYSTEMROOT",
        "SystemRoot",
        "WINDIR",
        "TMPDIR",
        "TMP",
        "TEMP",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
    ];
    const NETWORK: &[&str] = &[
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "CURL_CA_BUNDLE",
    ];
    command.env_clear();
    for &name in SYSTEM
        .iter()
        .chain(if network { NETWORK.iter() } else { [].iter() })
    {
        if let Some(v) = get(name) {
            command.env(name, v);
        }
    }
}
#[cfg(test)]
#[test]
fn research_process_env_never_requests_provider_credentials() {
    for network in [true, false] {
        let mut cmd = Command::new("never-spawn");
        let mut requested = Vec::new();
        configure_research_process(&mut cmd, network, |name| {
            requested.push(name.to_string());
            Some("synthetic".into())
        });
        assert!(!requested
            .iter()
            .any(|n| n.contains("API_KEY") || n.contains("TOKEN") || n.contains("PASSWORD")));
        assert_eq!(requested.iter().any(|n| n == "HTTPS_PROXY"), network);
        let normalize = |s: &str| {
            if cfg!(windows) {
                s.to_ascii_uppercase()
            } else {
                s.to_owned()
            }
        };
        let expected = requested
            .iter()
            .map(|s| normalize(s))
            .collect::<std::collections::BTreeSet<_>>();
        let actual = cmd
            .get_envs()
            .map(|(k, v)| {
                assert!(v.is_some());
                normalize(k.to_str().unwrap())
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(actual, expected);
    }
}
