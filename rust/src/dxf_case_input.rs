use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn rx(s: &str) -> Regex {
    Regex::new(s).expect("static owner instruction grammar")
}
fn metres(raw: &str, unit: &str) -> Option<f64> {
    let value = raw.parse::<f64>().ok()?;
    let scale = match unit.to_ascii_lowercase().as_str() {
        "毫米" | "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => 0.001,
        "厘米" | "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => 0.01,
        "米" | "m" | "meter" | "meters" | "metre" | "metres" => 1.,
        _ => return None,
    };
    let m = value * scale;
    m.is_finite().then_some(m)
}
fn evidence(c: &regex::Captures<'_>) -> Value {
    let m = c.get(0).unwrap();
    json!({"raw_text":m.as_str(),"byte_range":[m.start(),m.end()]})
}
/// A stated reference plan is distinct from a floor elevation or a grid match.
pub(crate) fn reference_plan_anchor_hint(text: &str) -> Option<Value> {
    let zh = rx(
        r"(?:以|采用|选用)\s*(首层|[一二三四五六七八九十百0-9]+层|屋顶层|屋面层|闷顶层)\s*(?:建筑(?:施工图)?)?\s*平面(?:图)?",
    );
    let en = rx(
        r"(?i)(?:use|using|take)\s+(?:the\s+)?(ground|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|[0-9]+(?:st|nd|rd|th)?)\s+(?:floor\s+)?(?:architectural\s+)?(?:floor\s+)?plan",
    );
    let hints=zh.captures_iter(text).chain(en.captures_iter(text)).filter_map(|c|
        Some(json!({"label":&c[1],"level_key":plan_level_key(&c[1])?,"role":"plan","evidence":evidence(&c)}))).collect::<Vec<_>>();
    let keys = hints
        .iter()
        .map(|v| v["level_key"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    if keys.len() == 1 {
        hints.first().cloned()
    } else {
        None
    }
}
pub(crate) fn plan_level_key(label: &str) -> Option<String> {
    let v = label.trim().to_lowercase();
    let n = match v.as_str() {
        "首层" | "一层" | "ground" | "first" | "1st" => 1,
        "二层" | "second" | "2nd" => 2,
        "三层" | "third" | "3rd" => 3,
        "四层" | "fourth" | "4th" => 4,
        "五层" | "fifth" => 5,
        "六层" | "sixth" => 6,
        "七层" | "seventh" => 7,
        "八层" | "eighth" => 8,
        "九层" | "ninth" => 9,
        "十层" | "tenth" => 10,
        "屋顶层" | "屋面层" | "roof" => return Some("roof".into()),
        "闷顶层" | "attic" => return Some("attic".into()),
        _ => v
            .trim_end_matches("层")
            .trim_end_matches("st")
            .trim_end_matches("nd")
            .trim_end_matches("rd")
            .trim_end_matches("th")
            .parse::<u32>()
            .ok()?,
    };
    (n > 0).then(|| format!("floor_{n}"))
}
pub(crate) fn actual_plan_title_matches(title: &str, owner_key: &str) -> bool {
    let lowercase = title.to_lowercase();
    if [
        "\u{697c}\u{68af}",
        "\u{5927}\u{6837}",
        "\u{8be6}\u{56fe}",
        "stair",
        "detail",
    ]
    .iter()
    .any(|w| lowercase.contains(w))
    {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    if !title.contains("平面") && !lower.contains("plan") {
        return false;
    }
    if title.contains("剖面")
        || title.contains("立面")
        || lower.contains("section")
        || lower.contains("elevation")
    {
        return false;
    }
    let range = rx(
        r"([一二三四五六七八九十0-9]+)\s*层?\s*(?:~|～|—|-|至)\s*([一二三四五六七八九十0-9]+)\s*层",
    );
    let en_range = rx(r"(?i)\bfloors?\s+([0-9]+)\s*(?:-|~|to)\s*([0-9]+)\b");
    let ranges = range
        .captures_iter(title)
        .map(|c| {
            (
                plan_level_key(&format!("{}层", &c[1])),
                plan_level_key(&format!("{}层", &c[2])),
            )
        })
        .chain(
            en_range
                .captures_iter(title)
                .map(|c| (plan_level_key(&c[1]), plan_level_key(&c[2]))),
        )
        .collect::<Vec<_>>();
    if !ranges.is_empty() {
        if ranges.len() != 1 {
            return false;
        }
        let (a, b) = &ranges[0];
        let ord = |v: &str| v.strip_prefix("floor_")?.parse::<u32>().ok();
        return a
            .as_deref()
            .and_then(ord)
            .zip(b.as_deref().and_then(ord))
            .zip(ord(owner_key))
            .is_some_and(|((lo, hi), n)| lo <= n && n <= hi);
    }
    let zh = rx(r"首层|[一二三四五六七八九十百0-9]+层|屋顶层|屋面层|闷顶层");
    let en = rx(
        r"(?i)\b(ground|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|[0-9]+(?:st|nd|rd|th)?)\s+floor\b",
    );
    let keys = zh
        .find_iter(title)
        .filter_map(|m| plan_level_key(m.as_str()))
        .chain(
            en.captures_iter(title)
                .filter_map(|c| plan_level_key(&c[1])),
        )
        .collect::<BTreeSet<_>>();
    keys.len() == 1 && keys.contains(owner_key)
}
/// A stated total may be the sum of adjacent stated spans. Accept a
/// single directed chain in the same owner paragraph only; cycles, branches,
/// duplicate or contradictory edges are not an orientation witness.
fn unique_stated_axis_span_chain(
    text: &str,
    direction_range: std::ops::Range<usize>,
    from: &str,
    to: &str,
    pairs: &[Value],
) -> Option<(f64, Value)> {
    if from == to {
        return None;
    }
    let before = text.get(..direction_range.start)?;
    let after = text.get(direction_range.end..)?;
    let start = ["\n\n", "\r\n\r\n"]
        .iter()
        .filter_map(|separator| before.rfind(*separator).map(|i| i + separator.len()))
        .max()
        .unwrap_or(0);
    let end = ["\n\n", "\r\n\r\n"]
        .iter()
        .filter_map(|separator| after.find(*separator).map(|i| direction_range.end + i))
        .min()
        .unwrap_or(text.len());
    let local = pairs
        .iter()
        .filter(|p| {
            let r = &p["evidence"]["byte_range"];
            r[0].as_u64()
                .zip(r[1].as_u64())
                .is_some_and(|(a, b)| a as usize >= start && b as usize <= end)
        })
        .collect::<Vec<_>>();
    let mut current = from;
    let mut seen = BTreeSet::new();
    let mut chain = Vec::new();
    let mut sum = 0.;
    while current != to {
        if !seen.insert(current) {
            return None;
        }
        let mut next = local.iter().filter(|p| p["from"] == current);
        let edge = *next.next()?;
        if next.next().is_some() {
            return None;
        }
        let next_label = edge["to"].as_str()?;
        if next_label == current || seen.contains(next_label) {
            return None;
        }
        if local
            .iter()
            .any(|p| p["from"] == next_label && p["to"] == current)
        {
            return None;
        }
        let span = edge["span_m"].as_f64()?;
        if !span.is_finite() || span <= 0. {
            return None;
        }
        sum += span;
        if !sum.is_finite() {
            return None;
        }
        chain.push(edge.clone());
        current = next_label;
    }
    if chain.len() < 2 {
        return None;
    }
    // A path that closes back from its declared endpoint to any preceding
    // axis does not establish a uniquely directed physical span.
    let mut pending = vec![to];
    let mut tail_seen = BTreeSet::new();
    while let Some(label) = pending.pop() {
        if seen.contains(label) {
            return None;
        }
        if tail_seen.insert(label) {
            for edge in &local {
                if edge["from"] == label {
                    pending.push(edge["to"].as_str()?);
                }
            }
        }
    }
    Some((
        sum,
        json!({"basis":"unique_directed_same_owner_paragraph_axis_pair_chain","explicit_axis_pair_spans":chain,"derived_span_m":sum,"axis_endpoints":[from,to],"owner_paragraph_byte_range":[start,end]}),
    ))
}

fn parse_instruction(text: &str) -> Value {
    let num = r"[+-]?(?:\d+(?:\.\d+)?|\.\d+)";
    let unit =
        r"(毫米|厘米|米|mm|cm|m|millimeters|millimetres|centimeters|centimetres|meters|metres)";
    // A stated input drawing unit is not an IFC export unit. Keep the
    // grammatical scope of the input drawing/DXF clause (including its
    // optional 1:1 qualifier); do not scan arbitrary dimensions for units.
    let input_unit = r"(毫米|厘米|米|millimeters?|millimetres?|centimeters?|centimetres?|meters?|metres?|mm\b|cm\b|m\b)";
    let unit_re = rx(&format!(
        r"(?i)(?:图纸(?:单位)?\s*(?:为|是|[:：])\s*|drawing\s+units?\s*(?:are|is|:|=)\s*|(?:输入|源)\s*DXF(?:文件|图纸)?\s*(?:按\s*1\s*[:：]\s*1\s*绘制\s*[，,]\s*)?(?:的)?单位\s*(?:为|是|[:：])\s*|(?:input|source)\s+DXFs?\s*(?:files?\s*)?(?:(?:are\s+)?drawn\s+at\s+1\s*:\s*1\s*(?:,|and)\s*(?:their\s+)?)?(?:units?\s*(?:are|is|:|=)\s*|in\s+)){input_unit}"
    ));
    let mut units = BTreeSet::new();
    let mut unit_refs = Vec::new();
    for c in unit_re.captures_iter(text) {
        if let Some(m) = metres("1", &c[1]) {
            units.insert(if m == 0.001 {
                "mm"
            } else if m == 0.01 {
                "cm"
            } else {
                "m"
            });
            unit_refs.push(evidence(&c));
        }
    }
    let chosen_unit = (units.len() == 1).then(|| *units.iter().next().unwrap());
    let origin_re = rx(&format!(
        r"(?i)(?:在\s*建筑\s*DXF\s*中(?:的)?坐标\s*(?:为|[:：])|architectural\s+DXF\s+(?:source\s+)?(?:origin|coordinates?)\s*(?:are|is|:|=))\s*[（(]\s*({num})\s*[,，]\s*({num})\s*[）)]\s*{unit}"
    ));
    let origins:Vec<_>=origin_re.captures_iter(text).filter_map(|c|Some(json!({
        "source_origin_xy_m":[metres(&c[1],&c[3])?,metres(&c[2],&c[3])?],"source_role":"architectural","evidence":evidence(&c)
    }))).collect();
    // An architect may define model zero by named axes, not by a
    // numerical coordinate in the drawing. Keep this distinct from a
    // measured source origin; geometry must witness the intersection.
    let named_origin_zh = rx(
        r"(?i)([A-Za-z0-9][A-Za-z0-9_.-]*)\s*轴\s*(?:与|和|及)\s*([A-Za-z0-9][A-Za-z0-9_.-]*)\s*轴\s*(?:的\s*)?(?:交点|交叉点)\s*(?:为|作为|是)\s*(?:平面|模型|坐标)?原点",
    );
    let named_origin_en = rx(
        r"(?i)(?:intersection\s+of\s+)?(?:axis\s+)([A-Za-z0-9][A-Za-z0-9_.-]*)\s+(?:and|with)\s+axis\s+([A-Za-z0-9][A-Za-z0-9_.-]*)\s*(?:intersection\s*)?(?:as|is|at)\s+(?:the\s+)?(?:plan(?:ar)?\s+|model\s+)?origin",
    );
    let named_origins: Vec<_> = named_origin_zh.captures_iter(text).chain(named_origin_en.captures_iter(text))
        .map(|c| json!({"labels":[&c[1],&c[2]],"basis":"owner_named_axis_intersection","evidence":evidence(&c)})).collect();
    let relative_axis = rx(
        r"(?i)([A-Za-z0-9][A-Za-z0-9_.-]*?)\s*轴?\s*(?:→|->|到|至|指向)\s*([A-Za-z0-9][A-Za-z0-9_.-]*?)\s*轴?\s*(?:为|定义为|是)\s*正\s*([XY])(?:\s*方向)?",
    );
    let axis_re = rx(
        r"(?i)(?:正\s*([XY])\s*由\s*([\p{L}\p{N}_.-]+)\s*轴\s*指向\s*([\p{L}\p{N}_.-]+)\s*轴|positive\s+([XY])\s+(?:from|runs\s+from)\s+(?:axis\s+)?([\p{L}\p{N}_.-]+)\s+to\s+(?:axis\s+)?([\p{L}\p{N}_.-]+))",
    );
    let nearby_span = rx(&format!(
        r"(?i)^\s*[,，;；]?\s*(?:两轴间距|(?:axis\s+)?(?:spacing|span)\s*[:=]?)\s*({num})\s*{unit}"
    ));
    let direct_pair = rx(&format!(
        r"(?i)([\p{{L}}\p{{N}}_.-]+?)\s*(?:轴)?\s*至\s*([\p{{L}}\p{{N}}_.-]+?)\s*轴间距\s*({num})\s*{unit}"
    ));
    let pairs:Vec<_>=direct_pair.captures_iter(text).filter_map(|c|Some(json!({"from":&c[1],"to":&c[2],"span_m":metres(&c[3],&c[4])?,"evidence":evidence(&c)}))).collect();
    let mut directions = Vec::new();
    for c in axis_re.captures_iter(text) {
        let i = if c.get(1).is_some() { 1 } else { 4 };
        let axis = c[i].to_ascii_lowercase();
        let from = c[i + 1].trim_end_matches('.');
        let to = c[i + 2].trim_end_matches('.');
        let end = c.get(0).unwrap().end();
        let direct = nearby_span.captures(&text[end..]).and_then(|s| {
            let hit = s.get(0)?;
            Some((
                metres(&s[1], &s[2])?,
                json!({"raw_text":hit.as_str(),"byte_range":[end+hit.start(),end+hit.end()]}),
            ))
        });
        let direct = direct.or_else(|| {
            let candidates: Vec<_> = pairs
                .iter()
                .filter(|p| p["from"] == from && p["to"] == to)
                .collect();
            if candidates.len() != 1 {
                return None;
            }
            Some((
                candidates[0]["span_m"].as_f64()?,
                candidates[0]["evidence"].clone(),
            ))
        });
        let direct = direct
            .or_else(|| unique_stated_axis_span_chain(text, c.get(0)?.range(), from, to, &pairs));
        directions.push(
            json!({"axis":axis,"labels":[from,to],"span_m":direct.as_ref().map(|x|x.0),
            "span_evidence":direct.map(|x|x.1),"evidence":evidence(&c)}),
        );
    }
    for c in relative_axis.captures_iter(text) {
        directions.push(json!({"axis":c[3].to_ascii_lowercase(),"labels":[&c[1],&c[2]],"span_m":null,"span_evidence":null,"evidence":evidence(&c)}));
    }
    let mut hints = json!({});
    if origins.len() == 1 {
        hints["source_origin_xy_m"] = origins[0]["source_origin_xy_m"].clone();
    }
    for axis in ["x", "y"] {
        let matches: Vec<_> = directions.iter().filter(|d| d["axis"] == axis).collect();
        if matches.len() == 1 {
            hints[format!("{axis}_axis_labels")] = matches[0]["labels"].clone();
            if !matches[0]["span_m"].is_null() {
                hints[format!("{axis}_axis_span_m")] = matches[0]["span_m"].clone();
            }
        }
    }
    if !named_origins.is_empty() {
        let starts = hints["x_axis_labels"][0]
            .as_str()
            .zip(hints["y_axis_labels"][0].as_str());
        let consistent = starts.is_some_and(|(a, b)| {
            a != b
                && named_origins.iter().all(|v| {
                    (v["labels"][0] == a && v["labels"][1] == b)
                        || (v["labels"][0] == b && v["labels"][1] == a)
                })
        });
        if !consistent {
            // Contradictory named anchor or direction remains reviewable;
            // do not silently choose another origin.
            hints.as_object_mut().unwrap().remove("x_axis_labels");
            hints.as_object_mut().unwrap().remove("y_axis_labels");
        }
    }
    let floor = r"(?:首层|[一二三四五六七八九十百地下负0-9]+层|闷顶层|屋面层)";
    let singles = rx(&format!(
        r"({floor})\s*完成面标高\s*(?:为|[:：])\s*({num})\s*{unit}"
    ));
    let english = rx(&format!(
        r"(?i)([\p{{L}}\p{{N}} _-]+?)\s+finished\s+(?:floor\s+)?elevation\s*(?:is|:|=)\s*({num})\s*{unit}"
    ));
    let lists = rx(&format!(
        r"({floor}(?:[、,，]\s*{floor})+)\s*完成面标高\s*依次为\s*({num}(?:[、,，]\s*{num})+)\s*{unit}"
    ));
    let mut levels = Vec::<Value>::new();
    let mut add_level = |label: &str, raw: &str, u: &str, e: Value| {
        if let Some(z) = metres(raw, u) {
            if !levels
                .iter()
                .any(|l| l["label"] == label && l["elevation_m"] == z)
            {
                levels.push(json!({"label":label,"elevation_m":z,"evidence":e,"basis":"owner_finished_floor_instruction"}));
            }
        }
    };
    for c in singles
        .captures_iter(text)
        .chain(english.captures_iter(text))
    {
        add_level(c[1].trim(), &c[2], &c[3], evidence(&c));
    }
    for c in lists.captures_iter(text) {
        let labels: Vec<_> = c[1].split(['、', ',', '，']).map(str::trim).collect();
        let nums: Vec<_> = c[2].split(['、', ',', '，']).map(str::trim).collect();
        if labels.len() == nums.len() {
            for (l, n) in labels.into_iter().zip(nums) {
                add_level(l, n, &c[3], evidence(&c));
            }
        }
    }
    // Explicit drawing zero tied to the project Z=0 is an owner datum,
    // not a claim that structural levels equal architectural finish.
    let zero_zh = rx(&format!(
        r"(?i)({floor})\s*(?:建筑)?完成面\s*(?:±|\+/-)?({num})\s*(?:为|作为|是|对应(?:于)?)\s*Z\s*=\s*0(?:\.0+)?\b"
    ));
    let zero_en = rx(&format!(
        r"(?i)(ground|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|[0-9]+(?:st|nd|rd|th)?)\s+(?:floor\s+)?(?:architectural\s+)?finished\s+(?:floor\s+)?(?:elevation|level|datum)\s*(?:±|\+/-)?({num})\s*(?:as|is|at|corresponds?\s+to|maps?\s+to)\s*Z\s*=\s*0(?:\.0+)?\b"
    ));
    for c in zero_zh
        .captures_iter(text)
        .chain(zero_en.captures_iter(text))
    {
        if c[2].parse::<f64>().ok() == Some(0.) {
            add_level(&c[1], "0", "m", evidence(&c));
        }
    }
    let mut result = json!({"instruction_unit_assumption":chosen_unit,"unit_evidence":unit_refs,
      "instruction_unit_conflict":units.len()>1,
      "source_origin_candidates":origins,"named_axis_origin_candidates":named_origins,"axis_direction_candidates":directions,"explicit_axis_pair_spans":pairs,
      "sheet_anchor_hints":hints,"reference_plan_hint":reference_plan_anchor_hint(text),"finished_level_elevations":levels,
      "physical_registration_verified":false,"measurement_verified":false,
      "vertical_rules_inferred":false,"unparsed_instruction_preserved":true});
    if units.len() > 1 {
        result["instruction_unit_conflict"] = json!(true);
    }
    result
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    case_root: PathBuf,
    out: PathBuf,
}
fn source_role(p: &Path) -> Option<&'static str> {
    match p.file_stem()?.to_str()?.to_ascii_lowercase().as_str() {
        "architecture" | "architectural" | "arch" | "建筑" => Some("architectural"),
        "structure" | "structural" | "struct" | "结构" => Some("structural"),
        _ => None,
    }
}
pub fn run_case_request(value: Value) -> Result<Value> {
    let req: Request =
        serde_json::from_value(value).map_err(|_| bad("case preparation request fields"))?;
    if !req.case_root.is_absolute()
        || !req.out.is_absolute()
        || req.out.exists()
        || !req.case_root.is_dir()
    {
        return Err(bad(
            "absolute existing case directory and fresh output required",
        ));
    }
    let input = req.case_root.join("input");
    let input = if input.is_dir() {
        input
    } else {
        req.case_root.clone()
    };
    let instruction = req.case_root.join("instruction.md");
    let instruction_bytes =
        fs::read(&instruction).map_err(|_| bad("owner instruction.md unreadable"))?;
    let text = std::str::from_utf8(&instruction_bytes)
        .map_err(|_| bad("owner instruction must be UTF-8"))?;
    let owner = parse_instruction(text);
    let instruction_sha = digest_file(&instruction, u64::MAX)?;
    let mut paths = Vec::new();
    for item in fs::read_dir(&input).map_err(|_| bad("case input directory unreadable"))? {
        let item = item.map_err(|_| bad("case input entry unreadable"))?;
        let p = item.path();
        if item
            .file_type()
            .map_err(|_| bad("case input type unreadable"))?
            .is_file()
            && p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("dxf"))
        {
            paths.push(p);
        }
    }
    paths.sort();
    let mut sources = Vec::new();
    let mut unmatched = Vec::new();
    for p in paths {
        let pin = digest_file(&p, u64::MAX)?;
        if let Some(role) = source_role(&p) {
            let mut source = json!({"id":role,"role":role,"path":p,"sha256":pin});
            if !owner["instruction_unit_assumption"].is_null() {
                source["unit_assumption"] = owner["instruction_unit_assumption"].clone();
            }
            sources.push(source);
        } else {
            unmatched.push(json!({"path":p,"sha256":pin,"role":"unknown"}));
        }
    }
    let complete = ["architectural", "structural"]
        .iter()
        .all(|role| sources.iter().filter(|s| s["role"] == *role).count() == 1)
        && unmatched.is_empty()
        && owner["instruction_unit_conflict"] != true;
    fs::create_dir(&req.out).map_err(|_| bad("fresh case output unavailable"))?;
    fs::write(req.out.join("instruction.md"), &instruction_bytes)
        .map_err(|_| bad("owner instruction copy failed"))?;
    let result = json!({"schema":"tomoai.cad2bim-prepared-case/1",
      "state":if complete{"case_inputs_prepared"}else{"case_inputs_unresolved"},
      "sources":sources,"unmatched_sources":unmatched,"instruction_sha256":instruction_sha,
      "instruction_leaf":"instruction.md","owner_hints":owner,
      "source_stage_only":true,"native_model_generated":false,"ifc_export_performed":false,
      "provider_calls":0,"independent_evaluation_performed":false});
    let data = serde_json::to_vec_pretty(&result).map_err(|_| bad("case result encoding"))?;
    fs::write(req.out.join("case-inputs.json"), data)
        .map_err(|_| bad("case result publication"))?;
    Ok(result)
}

#[cfg(test)]
mod input_unit_tests {
    use super::*;
    #[test]
    fn input_dxf_units_are_distinct_from_ifc_export_units() {
        let zh = parse_instruction(
            "输出 IFC 可用米或毫米，并声明单位。输入 DXF 按 1:1 绘制，单位为毫米。",
        );
        assert_eq!(zh["instruction_unit_assumption"], "mm");
        assert_eq!(zh["unit_evidence"].as_array().unwrap().len(), 1);
        let en = parse_instruction("IFC export units are metres. Input DXFs are drawn at 1:1, their units are millimeters.");
        assert_eq!(en["instruction_unit_assumption"], "mm");
        let output_only =
            parse_instruction("IFC export units are millimeters. The opening width is 900 mm.");
        assert!(output_only["instruction_unit_assumption"].is_null());
        let old = parse_instruction("图纸单位为厘米。");
        assert_eq!(old["instruction_unit_assumption"], "cm");
        let conflicting = parse_instruction("图纸单位为厘米。输入 DXF 单位为毫米。");
        assert!(conflicting["instruction_unit_assumption"].is_null());
        assert_eq!(conflicting["instruction_unit_conflict"], true);
    }
}

#[cfg(test)]
mod axis_span_chain_tests {
    use super::*;
    #[test]
    fn named_axis_intersection_and_corresponding_owner_zero_are_authored_datums() {
        let zh = parse_instruction(
            "以入口层平面 K 轴与 P 轴的交点为模型原点。首层建筑完成面 ±0.000 对应 Z = 0。",
        );
        assert_eq!(
            zh["named_axis_origin_candidates"][0]["labels"],
            json!(["K", "P"])
        );
        assert_eq!(zh["finished_level_elevations"][0]["elevation_m"], 0.0);
        assert_eq!(
            zh["finished_level_elevations"][0]["basis"],
            "owner_finished_floor_instruction"
        );
        assert_eq!(zh["measurement_verified"], false);
        let en = parse_instruction(
            "First floor finished elevation 0.000 corresponds to Z = 0.
Ground floor finished elevation 0.000 maps to Z = 0.",
        );
        assert_eq!(en["finished_level_elevations"].as_array().unwrap().len(), 2);
        assert!(parse_instruction("首层建筑完成面 +2.000 对应 Z = 0。 ")
            ["finished_level_elevations"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    #[test]
    #[ignore = "actual retained owner instruction only; no DXF read or model"]
    fn actual_retained_owner_corresponding_zero_and_axis_origin() {
        let p = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_OWNER_DATUM_INSTRUCTION").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_OWNER_DATUM_SHA").unwrap();
        assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
        let actual = parse_instruction(&fs::read_to_string(&p).unwrap());
        assert_eq!(
            actual["named_axis_origin_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(actual["finished_level_elevations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["elevation_m"] == 0.0));
        assert_eq!(actual["measurement_verified"], false);
        assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
    }
    #[test]
    fn unique_same_paragraph_axis_span_chain_is_evidence_not_guess() {
        let text =
            "正 X 由 10 轴指向 30 轴，10 至 20 轴间距 2400 毫米，20 至 30 轴间距 3100 毫米。";
        let o = parse_instruction(text);
        assert!((o["sheet_anchor_hints"]["x_axis_span_m"].as_f64().unwrap() - 5.5).abs() < 1e-9);
        let e = &o["axis_direction_candidates"][0]["span_evidence"];
        assert_eq!(
            e["basis"],
            "unique_directed_same_owner_paragraph_axis_pair_chain"
        );
        assert_eq!(e["explicit_axis_pair_spans"].as_array().unwrap().len(), 2);
        let conflicting = parse_instruction(&format!("{text}20 至 40 轴间距 1000 毫米。"));
        assert!(conflicting["sheet_anchor_hints"]["x_axis_span_m"].is_null());
        let reversed = parse_instruction(&format!("{text}20 至 10 轴间距 2400 毫米。"));
        assert!(reversed["sheet_anchor_hints"]["x_axis_span_m"].is_null());
        let closed = parse_instruction(&format!("{text}30 至 10 轴间距 5500 毫米。"));
        assert!(closed["sheet_anchor_hints"]["x_axis_span_m"].is_null());
        let detached = parse_instruction(
            "正 X 由 10 轴指向 30 轴，10 至 20 轴间距 2400 毫米。\n\n20 至 30 轴间距 3100 毫米。",
        );
        assert!(detached["sheet_anchor_hints"]["x_axis_span_m"].is_null());
        let direct = parse_instruction(&format!("{text}10 至 30 轴间距 5500 毫米。"));
        assert!(direct["axis_direction_candidates"][0]["span_evidence"]["raw_text"].is_string());
    }
    #[test]
    #[ignore = "actual retained owner instruction only; no DXF parse or model"]
    fn actual_retained_owner_axis_span_chain() {
        let p = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_CHAIN_OWNER_INSTRUCTION").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_CHAIN_OWNER_SHA").unwrap();
        assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
        let o = parse_instruction(&fs::read_to_string(&p).unwrap());
        let h = &o["sheet_anchor_hints"];
        assert!(h["source_origin_xy_m"].is_array());
        assert!(h["x_axis_span_m"].as_f64().is_some_and(|x| x > 0.));
        assert!(h["y_axis_span_m"].as_f64().is_some_and(|x| x > 0.));
        assert!(o["axis_direction_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["span_evidence"]["basis"]
                == "unique_directed_same_owner_paragraph_axis_pair_chain"));
        let inv = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_CHAIN_INVENTORY").unwrap());
        let inv_pin = std::env::var("TOMOAI_ACTUAL_CHAIN_INVENTORY_SHA").unwrap();
        assert_eq!(digest_file(&inv, u64::MAX).unwrap(), inv_pin);
        let before: Value =
            serde_json::from_reader(std::io::BufReader::new(fs::File::open(&inv).unwrap()))
                .unwrap();
        let old = before["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["nominal_mapping"]["matches_explicit_origin"] == true)
            .collect::<Vec<_>>();
        assert_eq!(old.len(), 1);
        let scopes =
            crate::dxf_semantic_inventory::retained_grid_scopes_for_test(&before, h).unwrap();
        let mapped = scopes["sheet_grid_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| {
                r["nominal_mapping"]["matches_explicit_origin"] == true
                    && r["nominal_mapping"]["linear_matrix"].is_array()
            })
            .collect::<Vec<_>>();
        assert_eq!(mapped.len(), 1);
        assert_eq!(
            mapped[0]["sheet_grid_candidate_id"],
            old[0]["sheet_grid_candidate_id"]
        );
        assert_eq!(
            mapped[0]["nominal_mapping"]["physical_registration_verified"],
            false
        );
        assert_eq!(digest_file(&inv, u64::MAX).unwrap(), inv_pin);
    }
}
