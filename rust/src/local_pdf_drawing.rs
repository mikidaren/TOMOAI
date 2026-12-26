//! Local PDF drawing recognition through an explicitly selected Poppler carrier.
//! SVG is derivative paper-space evidence, not CAD units or an exact original path.
use crate::{
    public_source_acquisition::{bounded_file, configure_research_process},
    types::{ErrorCode, Fault, Result},
};
use quick_xml::{events::Event, Reader};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[derive(Debug, Clone, Serialize)]
pub struct PaperLine {
    pub id: usize,
    pub start_pt: [f64; 2],
    pub end_pt: [f64; 2],
}
#[derive(Debug, Clone, Serialize)]
pub struct PdfPageReview {
    pub schema: &'static str,
    pub source_sha256: String,
    pub page: u32,
    pub svg_sha256: String,
    pub text_sha256: String,
    pub paper_view_box_pt: [f64; 4],
    pub text: String,
    pub lines: Vec<PaperLine>,
    pub other_path_count: usize,
    pub raster_or_image_count: usize,
    pub scale_verified: bool,
    pub geometry_generated: bool,
}
fn nums(s: &str) -> Option<Vec<f64>> {
    s.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && v.abs() <= 1e9)
        })
        .collect()
}
fn lines(d: &str, t: Option<&String>) -> Option<Vec<([f64; 2], [f64; 2])>> {
    let m = if let Some(t) = t {
        let a = nums(t.strip_prefix("matrix(")?.strip_suffix(')')?)?;
        if a.len() != 6 {
            return None;
        }
        a
    } else {
        vec![1., 0., 0., 1., 0., 0.]
    };
    let map = |p: [f64; 2]| {
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    };
    let mut tok = d.split_whitespace();
    let mut out = vec![];
    let mut first = None;
    let mut last = None;
    while let Some(k) = tok.next() {
        match k {
            "M" | "L" => {
                let p = map([tok.next()?.parse().ok()?, tok.next()?.parse().ok()?]);
                if !p.iter().all(|x| x.is_finite() && x.abs() <= 1e9) {
                    return None;
                }
                if k == "M" {
                    first = Some(p);
                } else {
                    let a = last?;
                    if a != p {
                        out.push((a, p));
                    }
                }
                last = Some(p);
            }
            "Z" => {
                let a = last?;
                let p = first?;
                if a != p {
                    out.push((a, p));
                }
                last = Some(p);
            }
            _ => return None,
        }
    }
    Some(out)
}
fn parse_svg(raw: &[u8]) -> Result<([f64; 4], Vec<PaperLine>, usize, usize)> {
    let mut r = Reader::from_reader(raw);
    let mut depth = 0usize;
    let mut defs = 0usize;
    let mut view = None;
    let mut found = vec![];
    let mut other = 0;
    let mut images = 0;
    loop {
        let e = r
            .read_event()
            .map_err(|_| bad("PDF vector derivative XML"))?;
        match e {
            Event::Start(ref x) | Event::Empty(ref x) => {
                let name = x.local_name();
                let name = name.as_ref();
                let mut a = BTreeMap::new();
                for q in x.attributes() {
                    let q = q.map_err(|_| bad("PDF SVG attributes"))?;
                    let k = q.key.as_ref().to_owned();
                    let v = q
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|_| bad("PDF SVG value"))?
                        .into_owned();
                    a.insert(k, v);
                }
                if depth == 0 && name == "svg" {
                    view = a
                        .get("viewBox")
                        .and_then(|v| nums(v))
                        .and_then(|v| v.try_into().ok());
                }
                if name == "defs" && matches!(e, Event::Start(_)) {
                    defs = depth + 1;
                }
                if name == "image" {
                    images += 1;
                }
                if name == "path" && defs == 0 {
                    if depth == 1
                        && a.get("fill").is_some_and(|v| v == "none")
                        && a.get("stroke").is_some_and(|v| v != "none")
                        && !a.contains_key("clip-path")
                        && !a.contains_key("mask")
                    {
                        if let Some(xs) = a.get("d").and_then(|d| lines(d, a.get("transform"))) {
                            for (start_pt, end_pt) in xs {
                                found.push(PaperLine {
                                    id: found.len() + 1,
                                    start_pt,
                                    end_pt,
                                });
                                if found.len() > 50_000 {
                                    return Err(bad("PDF page line budget"));
                                }
                            }
                        } else {
                            other += 1;
                        }
                    } else {
                        other += 1;
                    }
                }
                if matches!(e, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => {
                if depth == defs {
                    defs = 0;
                }
                depth = depth.checked_sub(1).ok_or_else(|| bad("PDF SVG nesting"))?;
            }
            Event::DocType(_) => return Err(bad("PDF SVG doctype unsupported")),
            Event::Eof => break,
            _ => {}
        }
    }
    let view: [f64; 4] = view.ok_or_else(|| bad("PDF page bounds absent"))?;
    if view[2] <= 0. || view[3] <= 0. {
        return Err(bad("PDF page bounds invalid"));
    }
    Ok((view, found, other, images))
}
fn run(tool: &Path, pin: &str, source: &Path, page: u32, kind: &str) -> Result<Vec<u8>> {
    if !tool.is_absolute() || hash(&bounded_file(tool, 64 * 1024 * 1024)?) != pin {
        return Err(bad("PDF carrier pin mismatch"));
    }
    let mut c = Command::new(tool);
    configure_research_process(&mut c, false, |k| std::env::var_os(k));
    if kind == "pdfinfo" {
        c.env("LC_ALL", "C").arg(source);
    } else {
        let page = page.to_string();
        c.args(["-f", &page, "-l", &page, kind]);
        if kind == "-png" {
            c.args(["-singlefile", "-scale-to", "1600"]);
        }
        c.arg(source).arg("-");
    }
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn().map_err(|_| bad("PDF carrier launch"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| bad("PDF carrier output"))?;
    let read = std::thread::spawn(move || {
        let mut b = vec![];
        stdout
            .by_ref()
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut b)
            .map(|_| b)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|_| bad("PDF carrier wait"))? {
            break s;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(bad("PDF carrier timeout"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let b = read
        .join()
        .map_err(|_| bad("PDF carrier read"))?
        .map_err(|_| bad("PDF carrier read"))?;
    if !status.success() || b.len() > 16 * 1024 * 1024 {
        return Err(bad("PDF carrier failed or output cap"));
    }
    Ok(b)
}
/// Actual selected local PDF page count, via an explicitly pinned pdfinfo executable.
/// No document metadata or content is returned to the model by this function.
pub fn inspect_pdf_page_count(
    source: &Path,
    expected_sha: &str,
    pdfinfo_path: &Path,
    pdfinfo_sha: &str,
) -> Result<u32> {
    if !source.is_absolute() {
        return Err(bad("absolute PDF required"));
    }
    let raw = bounded_file(source, 128 * 1024 * 1024)?;
    if !raw.starts_with(b"%PDF-") || hash(&raw) != expected_sha {
        return Err(bad("PDF source pin mismatch"));
    }
    let info = run(pdfinfo_path, pdfinfo_sha, source, 0, "pdfinfo")?;
    if hash(&bounded_file(source, 128 * 1024 * 1024)?) != expected_sha {
        return Err(bad("PDF source changed"));
    }
    let info = std::str::from_utf8(&info).map_err(|_| bad("PDF page count output"))?;
    let mut pages = info
        .lines()
        .filter_map(|l| l.strip_prefix("Pages:"))
        .map(|v| v.trim().parse::<u32>());
    let count = pages
        .next()
        .and_then(|v| v.ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| bad("PDF page count unavailable"))?;
    if pages.next().is_some() {
        return Err(bad("ambiguous PDF page count"));
    }
    Ok(count)
}
/// Host-selected PDF and executables only. No network, no source scale inference.
pub fn review_page(
    source: &Path,
    pin: &str,
    page: u32,
    cairo: &Path,
    cairo_pin: &str,
    text: &Path,
    text_pin: &str,
) -> Result<PdfPageReview> {
    if !source.is_absolute() || page == 0 {
        return Err(bad("absolute PDF and one-based page required"));
    }
    let raw = bounded_file(source, 128 * 1024 * 1024)?;
    if !raw.starts_with(b"%PDF-") || hash(&raw) != pin {
        return Err(bad("PDF source pin mismatch"));
    }
    let svg = run(cairo, cairo_pin, source, page, "-svg")?;
    let txt = run(text, text_pin, source, page, "-layout")?;
    if hash(&bounded_file(source, 128 * 1024 * 1024)?) != pin {
        return Err(bad("PDF source changed"));
    }
    let (view, lines, other, images) = parse_svg(&svg)?;
    Ok(PdfPageReview {
        schema: "tomoai.local-pdf-page-review/1",
        source_sha256: pin.into(),
        page,
        svg_sha256: hash(&svg),
        text_sha256: hash(&txt),
        paper_view_box_pt: view,
        text: String::from_utf8(txt).map_err(|_| bad("PDF text UTF8"))?,
        lines,
        other_path_count: other,
        raster_or_image_count: images,
        scale_verified: false,
        geometry_generated: false,
    })
}
/// Trusted locally reviewed page, explicit user scale denominator (1:N),
/// selected line IDs. This is a proposal for a new isolated curve document.
pub fn prepare_lines(review: &PdfPageReview, ids: &[usize], denominator: u32) -> Result<Value> {
    if denominator == 0 || denominator > 100000 || ids.is_empty() || ids.len() > 256 {
        return Err(bad(
            "explicit 1:N paper scale and 1..256 selected lines required",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut commands = vec![];
    let f = 0.0254 / 72. * f64::from(denominator);
    for id in ids {
        if !seen.insert(id) {
            return Err(bad("duplicate selected PDF line"));
        }
        let l = review
            .lines
            .iter()
            .find(|l| l.id == *id)
            .ok_or_else(|| bad("unknown PDF line"))?;
        let xyz = |p: [f64; 2]| json!({"x":p[0]*f,"y":(review.paper_view_box_pt[3]-p[1])*f,"z":0.});
        commands.push(json!({"type":"line","id":format!("pdf-page-{}-line-{}",review.page,id),"start":xyz(l.start_pt),"end":xyz(l.end_pt)}));
    }
    Ok(
        json!({"schema":"tomoai.local-pdf-reference-plan/1","source_sha256":review.source_sha256,"page":review.page,"svg_sha256":review.svg_sha256,"selected_line_ids":ids,"declared_scale_denominator":denominator,"scale_verified":false,"geometry_generated":false,"project_write_authorized":false,"native_batch":{"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}}),
    )
}

/// A selected PDF page raster is a local visual derivative only. The existing
/// explicit local image vision grant is separately required to disclose it.
pub fn render_page(
    source: &Path,
    pin: &str,
    page: u32,
    cairo: &Path,
    cairo_pin: &str,
    out: &Path,
) -> Result<Value> {
    use std::io::Write;
    if !source.is_absolute() || !out.is_absolute() || page == 0 {
        return Err(bad("absolute PDF, page and fresh image output required"));
    }
    let b = bounded_file(source, 128 * 1024 * 1024)?;
    if !b.starts_with(b"%PDF-") || hash(&b) != pin {
        return Err(bad("PDF source pin mismatch"));
    }
    let png = run(cairo, cairo_pin, source, page, "-png")?;
    if hash(&bounded_file(source, 128 * 1024 * 1024)?) != pin {
        return Err(bad("PDF source changed"));
    }
    let mut reader = png::Decoder::new(std::io::Cursor::new(&png))
        .read_info()
        .map_err(|_| bad("PDF raster PNG"))?;
    let n = reader
        .output_buffer_size()
        .ok_or_else(|| bad("PDF raster bounds"))?;
    if n > 16 * 1024 * 1024 {
        return Err(bad("PDF raster bounds"));
    }
    let mut pixels = vec![0; n];
    let info = reader
        .next_frame(&mut pixels)
        .map_err(|_| bad("PDF raster decode"))?;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .map_err(|_| bad("PDF raster output occupied"))?;
    f.write_all(&png).map_err(|_| bad("PDF raster write"))?;
    Ok(
        json!({"schema":"tomoai.local-pdf-page-image/1","source_sha256":pin,"page":page,"image_sha256":hash(&png),"image_bytes":png.len(),"dimensions_px":[info.width,info.height],"scale_verified":false,"native_geometry_generated":false,"provider_calls":0,"vision_disclosure_authorized":false}),
    )
}
pub const TOOL: &str = "tomoai_local_pdf_drawing";
pub fn schema() -> Value {
    json!({"oneOf":[{"type":"object","properties":{"operation":{"const":"inspect"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":128}},"required":["operation","offset","limit"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"prepare_lines"},"line_ids":{"type":"array","items":{"type":"integer","minimum":1},"minItems":1,"maxItems":256},"scale_denominator":{"type":"integer","minimum":1,"maximum":100000}},"required":["operation","line_ids","scale_denominator"],"additionalProperties":false}]})
}
pub fn call(review: &PdfPageReview, args: &Value) -> Result<Value> {
    let a = args
        .as_object()
        .ok_or_else(|| bad("PDF tool named object"))?;
    match a.get("operation").and_then(Value::as_str) {
        Some("inspect") if a.len() == 3 => {
            let offset = a
                .get("offset")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| bad("PDF line offset"))?;
            let limit = a
                .get("limit")
                .and_then(Value::as_u64)
                .filter(|v| (1..=128).contains(v))
                .ok_or_else(|| bad("PDF line limit"))? as usize;
            Ok(
                json!({"schema":review.schema,"source_sha256":review.source_sha256,"svg_sha256":review.svg_sha256,"page":review.page,"paper_view_box_pt":review.paper_view_box_pt,"text_excerpt":review.text.chars().take(4096).collect::<String>(),"line_count":review.lines.len(),"lines":review.lines.iter().skip(offset).take(limit).collect::<Vec<_>>(),"other_path_count":review.other_path_count,"raster_or_image_count":review.raster_or_image_count,"scale_verified":false,"geometry_generated":false}),
            )
        }
        Some("prepare_lines") if a.len() == 3 => {
            let ids = a
                .get("line_ids")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("PDF line IDs"))?
                .iter()
                .map(|v| {
                    v.as_u64()
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or_else(|| bad("PDF line ID"))
                })
                .collect::<Result<Vec<_>>>()?;
            let scale = a
                .get("scale_denominator")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| bad("PDF scale assumption"))?;
            prepare_lines(review, &ids, scale)
        }
        _ => Err(bad("unknown PDF drawing operation")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paper_lines_exclude_glyphs_curves_and_unsupported_groups() {
        let svg=br#"<svg viewBox="0 0 288 216"><defs><path d="M 0 0 L 1 1"/><image/></defs><path fill="none" stroke="black" d="M 72 72 L 216 72 L 216 144 L 72 144 Z M 72 72" transform="matrix(1, 0, 0, -1, 0, 216)"/><path fill="none" stroke="black" d="M 0 0 C 1 2 3 4 5 6"/><g transform="translate(10 10)"><path fill="none" stroke="black" d="M 0 0 L 3 4"/></g></svg>"#;
        let (view, lines, other, images) = parse_svg(svg).unwrap();
        assert_eq!(view, [0., 0., 288., 216.]);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].start_pt, [72., 144.]);
        assert_eq!(lines[0].end_pt, [216., 144.]);
        assert_eq!(other, 2);
        assert_eq!(images, 1);
    }
}
