//! Read-only XY visualization of already admitted DXF native source pages.
//! Scope identity and source authority stay with the owning host.
use crate::{
    dxf_prepared_pages::{PreparedDxfPagePin, PreparedDxfPages},
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}
fn xy(v: &Value) -> Option<[f64; 2]> {
    if v.is_array() {
        Some([num(&v[0])?, num(&v[1])?])
    } else {
        Some([num(&v["x"])?, num(&v["y"])?])
    }
}
fn bounds(v: &Value) -> Option<[f64; 4]> {
    let b = [num(&v[0])?, num(&v[1])?, num(&v[2])?, num(&v[3])?];
    (b[0] < b[2] && b[1] < b[3]).then_some(b)
}
fn include(b: &mut [f64; 4], p: [f64; 2]) {
    for k in 0..2 {
        b[k] = b[k].min(p[k]);
        b[k + 2] = b[k + 2].max(p[k]);
    }
}
struct Raster {
    pixels: Vec<u8>,
    w: u32,
    h: u32,
    b: [f64; 4],
    scale: f64,
    center: [f64; 2],
}
impl Raster {
    fn new(b: [f64; 4], w: u32, h: u32) -> Result<Self> {
        if !(128..=2048).contains(&w) || !(128..=2048).contains(&h) {
            return Err(bad("source crop dimensions"));
        }
        let scale = ((w as f64 - 32.) / (b[2] - b[0])).min((h as f64 - 32.) / (b[3] - b[1]));
        if !scale.is_finite() || scale <= 0. {
            return Err(bad("source crop extent"));
        }
        Ok(Self {
            pixels: vec![255; (w * h * 3) as usize],
            w,
            h,
            b,
            scale,
            center: [b[0] + (b[2] - b[0]) * 0.5, b[1] + (b[3] - b[1]) * 0.5],
        })
    }
    fn pixel(&self, p: [f64; 2]) -> [f64; 2] {
        [
            (p[0] - self.center[0]) * self.scale + self.w as f64 * 0.5,
            (self.center[1] - p[1]) * self.scale + self.h as f64 * 0.5,
        ]
    }
    fn mark(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32 {
            let k = (y as usize * self.w as usize + x as usize) * 3;
            self.pixels[k..k + 3].copy_from_slice(&c);
        }
    }
    // Clip in world coordinates before rasterizing. A crossing line is drawn
    // only inside the requested source region, never fitted/clamped as geometry.
    fn line(&mut self, a: [f64; 2], z: [f64; 2], c: [u8; 3]) -> bool {
        let d = [z[0] - a[0], z[1] - a[1]];
        let (mut lo, mut hi) = (0f64, 1f64);
        for k in 0..2 {
            if d[k] == 0. {
                if a[k] < self.b[k] || a[k] > self.b[k + 2] {
                    return false;
                }
                continue;
            }
            let p = (self.b[k] - a[k]) / d[k];
            let q = (self.b[k + 2] - a[k]) / d[k];
            lo = lo.max(p.min(q));
            hi = hi.min(p.max(q));
        }
        if lo > hi {
            return false;
        }
        let p = self.pixel([a[0] + lo * d[0], a[1] + lo * d[1]]);
        let q = self.pixel([a[0] + hi * d[0], a[1] + hi * d[1]]);
        if !p.into_iter().chain(q).all(f64::is_finite) {
            return false;
        }
        let (mut x, mut y) = (p[0].round() as i32, p[1].round() as i32);
        let (ex, ey) = (q[0].round() as i32, q[1].round() as i32);
        let dx = (ex - x).abs();
        let dy = -(ey - y).abs();
        let sx = if x < ex { 1 } else { -1 };
        let sy = if y < ey { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.mark(x, y, c);
            if x == ex && y == ey {
                break;
            }
            let e = 2 * err;
            if e >= dy {
                err += dy;
                x += sx;
            }
            if e <= dx {
                err += dx;
                y += sy;
            }
        }
        true
    }
    fn anchor(&mut self, p: [f64; 2]) -> Option<[i32; 2]> {
        if p[0] < self.b[0] || p[0] > self.b[2] || p[1] < self.b[1] || p[1] > self.b[3] {
            return None;
        }
        let p = self.pixel(p);
        let (x, y) = (p[0].round() as i32, p[1].round() as i32);
        // Advisory locator only, not a fabricated typeface or CAD entity.
        for k in -3..=3 {
            self.mark(x + k, y, [174, 34, 34]);
            self.mark(x, y + k, [174, 34, 34]);
        }
        Some([x, y])
    }
    fn curve(&mut self, row: &Value) -> Option<bool> {
        let c = &row["curve"];
        let kind = c["kind"].as_str()?;
        let color = [32, 38, 48];
        if kind == "line" {
            let a = xy(&c["start"])?;
            let b = xy(&c["end"])?;
            let t0 = num(&row["domain"]["min"])?;
            let t1 = num(&row["domain"]["max"])?;
            let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            return Some(self.line(at(t0), at(t1), color));
        }
        if !matches!(kind, "arc" | "circle" | "ellipse") {
            return None;
        }
        let f = &c["frame"];
        let o = xy(&f["origin"])?;
        let x = xy(&f["x_axis"])?;
        let y = xy(&f["y_axis"])?;
        let (rx, ry) = if kind == "ellipse" {
            (num(&c["radius_x"])?, num(&c["radius_y"])?)
        } else {
            let r = num(&c["radius"])?;
            (r, r)
        };
        let a = num(&row["domain"]["min"])?;
        let b = num(&row["domain"]["max"])?;
        if rx <= 0. || ry <= 0. || b <= a {
            return None;
        }
        // Display-only chord approximation of the actual analytic domain.
        // No derived segment is returned as an editable CAD curve.
        let n = ((b - a) * ((rx.max(ry) * self.scale).sqrt().max(8.)))
            .ceil()
            .clamp(8., 2048.) as usize;
        let at = |t: f64| {
            [
                o[0] + rx * t.cos() * x[0] + ry * t.sin() * y[0],
                o[1] + rx * t.cos() * x[1] + ry * t.sin() * y[1],
            ]
        };
        let mut drawn = false;
        let mut p = at(a);
        for i in 1..=n {
            let q = at(a + (b - a) * i as f64 / n as f64);
            drawn |= self.line(p, q, color);
            p = q;
        }
        Some(drawn)
    }
}
/// The owner supplies an existing pinned inventory and an approved actual scope
/// ID (never arbitrary model coordinates or a model-supplied file path).
/// The produced PNG is source visualization only, with explicit native label
/// anchors and exact decoded text in an adjacent legend receipt. Native DXF
/// text shaping/font rendering is not currently available to this carrier.
pub fn capture_dxf_source_scope(
    source: &InventoryPin,
    native: &Path,
    native_sha: &str,
    approved_scope_id: &str,
    out: &Path,
    width: u32,
    height: u32,
) -> Result<Value> {
    if !out.is_absolute() || out.exists() {
        return Err(bad("fresh host-owned source crop output required"));
    }
    let inv = load_inventory(source, native, native_sha)?;
    let scopes = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .ok_or_else(|| bad("actual source grid scopes"))?;
    let actual: Vec<_> = scopes
        .iter()
        .filter(|v| v["sheet_grid_candidate_id"] == approved_scope_id)
        .collect();
    let (scope, grid, scope_basis) = if let [scope] = actual.as_slice() {
        (
            (*scope).clone(),
            bounds(&scope["grid_bounds_xy_m"]).ok_or_else(|| bad("actual source scope bounds"))?,
            "sheet_grid_candidate",
        )
    } else if actual.is_empty() {
        // Existing deterministic navigation candidates, not semantic sheet
        // identities. Reuse the admitted inventory, not a new source parse.
        let roi = crate::dxf_spatial_roi_candidates::build_candidates(&inv)?;
        let mut rows = roi["levels"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|level| level["candidates"].as_array().into_iter().flatten())
            .filter(|v| v["candidate_id"] == approved_scope_id);
        let row = rows
            .next()
            .ok_or_else(|| bad("approved source scope not in inventory or ROI candidates"))?;
        if rows.next().is_some() {
            return Err(bad("source ROI identity ambiguous"));
        }
        (
            row.clone(),
            bounds(&row["bounds_xy_m"]).ok_or_else(|| bad("actual ROI candidate bounds"))?,
            "spatial_navigation_candidate",
        )
    } else {
        return Err(bad("source scope identity ambiguous"));
    };
    let mut region = grid;
    // Include only title/axis anchors actually associated by the owning inventory.
    for t in scope["title_candidates"].as_array().into_iter().flatten() {
        if let Some(p) = xy(&t["anchor_xy_m"]) {
            include(&mut region, p);
        }
    }
    for group in scope["located_axis_labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        for o in group["occurrences"].as_array().into_iter().flatten() {
            if let Some(p) = xy(&o["source"]["anchor_xy_m"]) {
                include(&mut region, p);
            }
        }
    }
    let mut raster = Raster::new(region, width, height)?;
    let pin: PreparedDxfPagePin = serde_json::from_value(inv["prepared_pages"].clone())
        .map_err(|_| bad("prepared source page pin"))?;
    let (carrier, carrier_sha) = match (&source.source_native, &source.source_native_sha256) {
        (Some(p), Some(s)) => (p.as_path(), s.as_str()),
        (None, None) => (native, native_sha),
        _ => return Err(bad("source carrier pin")),
    };
    let pages = PreparedDxfPages::load(
        pin,
        &source.drawing,
        &source.source_sha256,
        carrier,
        carrier_sha,
        source.unit_assumption.as_deref(),
    )?;
    let mut records = BTreeMap::new();
    let mut visible = Vec::new();
    let mut kinds = BTreeMap::<String, u64>::new();
    let mut omitted = BTreeMap::<String, u64>::new();
    let mut geometry_pins = Vec::new();
    let mut label_pins = Vec::new();
    let mut outside = 0u64;
    let mut count = 0u64;
    for item in pages.geometry_pages()? {
        let (p, page) = item?;
        geometry_pins.push(p["sha256"].clone());
        let report = &page["report"];
        for r in report["source_records"]
            .as_array()
            .ok_or_else(|| bad("actual native records"))?
        {
            records.insert(r["ordinal"].as_u64().ok_or_else(||bad("source ordinal"))?,json!({"handle":r["handle"],"occurrence_path":r["occurrence_path"],"layer":r["layer"],"kind":r["kind"]}));
        }
        for row in report["curves"]
            .as_array()
            .ok_or_else(|| bad("actual native curves"))?
        {
            count += 1;
            let kind = row["curve"]["kind"]
                .as_str()
                .unwrap_or("unknown")
                .to_owned();
            match raster.curve(row) {
                Some(true) => {
                    *kinds.entry(kind).or_default() += 1;
                    visible.push(json!({"source_record":row["source_record"],"segment":row["segment"],"page_sha256":p["sha256"]}));
                }
                Some(false) => outside += 1,
                None => *omitted.entry(kind).or_default() += 1,
            }
        }
    }
    for v in &mut visible {
        let id = v["source_record"]
            .as_u64()
            .ok_or_else(|| bad("visible source ordinal"))?;
        v["reference"] = records
            .get(&id)
            .ok_or_else(|| bad("visible source handle unavailable"))?
            .clone();
    }
    let mut labels = Vec::new();
    let mut label_outside = 0u64;
    let mut unlocated = 0u64;
    for item in pages.label_pages()? {
        let (p, page) = item?;
        label_pins.push(p["sha256"].clone());
        for l in page["rows"]
            .as_array()
            .ok_or_else(|| bad("actual native label rows"))?
        {
            let Some(a) = xy(&l["nominal_world_anchor_metres"]) else {
                unlocated += 1;
                continue;
            };
            if let Some(pixel) = raster.anchor(a) {
                let identity = json!([
                    source.source_sha256,
                    p["sha256"],
                    l["source"],
                    l["occurrence_path"],
                    a,
                    l["raw_text"]
                ]);
                let evidence_id = Sha256::digest(
                    serde_json::to_vec(&identity).map_err(|_| bad("label evidence identity"))?,
                )
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
                labels.push(json!({"label_evidence_id":evidence_id,"anchor_normalized":[pixel[0] as f64/width as f64,pixel[1] as f64/height as f64],"anchor_xy_m":a,"anchor_pixel":pixel,"raw_text":l["raw_text"],"display_text":l["display_text"],"source":l["source"],"occurrence_path":l["occurrence_path"],"layer":l["effective_layer"],"page_sha256":p["sha256"]}));
            } else {
                label_outside += 1;
            }
        }
    }
    if visible.is_empty() {
        return Err(bad("source region contains no rasterized actual curve"));
    }
    if count != pages.index["curve_count"].as_u64().unwrap_or(u64::MAX) {
        return Err(bad("source crop did not read all native curves"));
    }
    fs::create_dir(out).map_err(|_| bad("source crop output directory"))?;
    let png = out.join("source-roi.png");
    {
        let file = fs::File::create(&png).map_err(|_| bad("source crop PNG output"))?;
        let mut enc = png::Encoder::new(file, width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Balanced);
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&raster.pixels))
            .map_err(|_| bad("source crop PNG encoding"))?;
    }
    let legend = json!({"schema":"tomoai.dxf-source-roi-legend/1","source_sha256":source.source_sha256,"scope_id":approved_scope_id,"label_rows":labels,"visible_curve_references":visible});
    let legend_path = out.join("legend.json");
    fs::write(
        &legend_path,
        serde_json::to_vec(&legend).map_err(|_| bad("source crop legend encoding"))?,
    )
    .map_err(|_| bad("source crop legend output"))?;
    // A small actual label projection for the multimodal planning frame.
    // Prioritize the source's associated title and axis locators, not inferred
    // semantics. The complete pinned legend remains available to the host.
    let mut priority = Vec::new();
    for t in scope["title_candidates"].as_array().into_iter().flatten() {
        priority.push(json!([t["source"], t["occurrence_path"]]));
    }
    for group in scope["located_axis_labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        for o in group["occurrences"].as_array().into_iter().flatten() {
            priority.push(json!([
                o["source"]["source"],
                o["source"]["occurrence_path"]
            ]));
        }
    }
    let mut short: Vec<_> = labels.iter().collect();
    short.sort_by_key(|row| !priority.contains(&json!([row["source"], row["occurrence_path"]])));
    let compact=short.into_iter().take(64).map(|r|{
        let text=r["display_text"].as_str().or_else(||r["raw_text"].as_str()).unwrap_or("");
        let excerpt=text.chars().take(96).collect::<String>();
        json!({"label_evidence_id":r["label_evidence_id"],"anchor_normalized":r["anchor_normalized"],"anchor_pixel":r["anchor_pixel"],"text":excerpt,"text_truncated":text.chars().count()>96,"layer":r["layer"],"source":r["source"],"occurrence_path":r["occurrence_path"],"page_sha256":r["page_sha256"]})
    }).collect::<Vec<_>>();
    let receipt = json!({"schema":"tomoai.dxf-source-roi-visual/1","state":"source_scope_raster_ready","source_id":source.source_id,"source_sha256":source.source_sha256,"inventory_sha256":source.inventory_sha256,"native_sha256":carrier_sha,"prepared_index_sha256":pages.pin.index_sha256,
        "scope_id":approved_scope_id,"scope_basis":scope_basis,"scope_bounds_xy_m":grid,"region_xy":region,"source_units":pages.index["resolved_units"],"native_page_pins":{"geometry":geometry_pins,"labels":label_pins},
        "pixel_mapping":{"world_anchor_xy_m":raster.center,"anchor_pixel":[width as f64*0.5,height as f64*0.5],"pixels_per_metre":raster.scale,"x_right":true,"y_up":true},"width":width,"height":height,"png_sha256":digest_file(&png,16*1024*1024)?,"raster_basis":"TOMOAI read-only XY raster of pinned native DXF source pages, not native authored-model renderer","legend_sha256":digest_file(&legend_path,u64::MAX)?,
        "actual_curve_count":count,"rasterized_curve_count":visible.len(),"rasterized_kind_counts":kinds,"outside_region_curve_count":outside,"unsupported_or_invalid_curve_counts_global":omitted,"native_unadmitted_record_count":inv["native_unadmitted_records"],
        "actual_label_anchor_count":labels.len(),"compact_label_legend":{"rows":compact,"total_actual_anchors":labels.len(),"returned":compact.len(),"remaining_in_pinned_legend":labels.len().saturating_sub(compact.len()),"normalized_pixel_origin":"top_left"},"outside_region_label_count":label_outside,"unlocated_label_count":unlocated,"text_glyphs_rendered":false,"label_rendering":"red crosses at actual native anchors; exact decoded raw/display text in pinned legend, font/layout not rendered",
        "rasterized_curve_scope":"actual admitted source XY strokes; analytic curves tessellated for display only; no fill or reconstruction","native_source_reparse":false,"measurement_verified":false,"sheet_identity_verified":false,"physical_registration_verified":false,"project_write_authorized":false});
    fs::write(
        out.join("receipt.json"),
        serde_json::to_vec(&receipt).map_err(|_| bad("source crop receipt encoding"))?,
    )
    .map_err(|_| bad("source crop receipt output"))?;
    Ok(receipt)
}
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    #[ignore = "actual generic DXF source pair and local native carrier"]
    fn actual_dxf_scope_visual_from_prepared_pages() {
        let fixture = PathBuf::from(std::env::var_os("TOMOAI_CASE_RESUME_FIXTURE").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_DXF_SCOPE_VISUAL_OUT").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        fs::create_dir(&out).unwrap();
        let case = out.join("case");
        fs::create_dir(&case).unwrap();
        let raw = fs::read_to_string(fixture.join("user-selected-a.dxf"))
            .unwrap()
            .replace("\r\n", "\n");
        let (before, after) = raw.rsplit_once("0\nENDSEC\n0\nEOF").unwrap();
        // Self-authored generic circle and arc inside the first grid, and a
        // line deliberately crossing the viewport to exercise true clipping.
        let extra="0\nCIRCLE\n5\nF001\n8\nGRID\n10\n4000\n20\n4000\n30\n0\n40\n500\n0\nARC\n5\nF002\n8\nGRID\n10\n5000\n20\n4000\n30\n0\n40\n600\n50\n0\n51\n180\n0\nLINE\n5\nF003\n8\nA-WALL\n10\n-5000\n20\n2000\n30\n0\n11\n1000\n21\n2000\n31\n0\n";
        let arch = case.join("architectural.dxf");
        fs::write(&arch, format!("{before}{extra}0\nENDSEC\n0\nEOF{after}")).unwrap();
        fs::copy(
            fixture.join("user-selected-b.dxf"),
            case.join("structural.dxf"),
        )
        .unwrap();
        fs::write(case.join("instruction.md"),"Drawing units: mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m.").unwrap();
        let original = digest_file(&arch, u64::MAX).unwrap();
        let native_sha = digest_file(&native, 1024 * 1024 * 1024).unwrap();
        let pipeline=crate::dxf_case_pipeline::run_case_sources(json!({"case_root":case,"out":out.join("sources"),"native":native,"native_sha256":native_sha,"axis_match_tolerance_mm":1.0})).unwrap();
        assert_eq!(pipeline["state"], "full_case_sources_ready");
        let ip: InventoryPin = serde_json::from_value(
            pipeline["inventory_pins"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["source_id"] == "architectural")
                .unwrap()
                .clone(),
        )
        .unwrap();
        let inv = load_inventory(&ip, &native, &native_sha).unwrap();
        let actual = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| {
                s["title_candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["raw_text"] == "FIRST FLOOR PLAN")
            })
            .unwrap();
        let id = actual["sheet_grid_candidate_id"].as_str().unwrap();
        let crop = out.join("roi");
        let receipt =
            capture_dxf_source_scope(&ip, &native, &native_sha, id, &crop, 1200, 1000).unwrap();
        let legend: Value =
            serde_json::from_slice(&fs::read(crop.join("legend.json")).unwrap()).unwrap();
        for h in ["F001", "F002", "F003"] {
            assert!(
                legend["visible_curve_references"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["reference"]["handle"] == h),
                "{h}"
            );
        }
        assert_eq!(receipt["rasterized_kind_counts"]["arc"], 1);
        assert_eq!(receipt["rasterized_kind_counts"]["circle"], 1);
        assert!(legend["label_rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["raw_text"] == "FIRST FLOOR PLAN"));
        assert!(!legend["label_rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["raw_text"] == "SECOND FLOOR PLAN"));
        assert_eq!(receipt["text_glyphs_rendered"], false);
        assert_eq!(digest_file(&arch, u64::MAX).unwrap(), original);
        assert_eq!(receipt["native_source_reparse"], false);
        let f = fs::File::open(crop.join("source-roi.png")).unwrap();
        let mut decoder = png::Decoder::new(std::io::BufReader::new(f))
            .read_info()
            .unwrap();
        let mut buf = vec![0; decoder.output_buffer_size().unwrap()];
        let frame = decoder.next_frame(&mut buf).unwrap();
        assert_eq!((frame.width, frame.height), (1200, 1000));
        assert!(buf.chunks_exact(3).any(|p| p == [32, 38, 48]));
        assert!(buf.chunks_exact(3).any(|p| p == [174, 34, 34]));
    }
}
