//! Source text observation ledger. Exact UTF-8 byte offsets and rational unit
//! conversion are checked; lexical observations are not survey/factual truth.
//! No source fetching, model invocation, geometry generation or write rights.
use crate::{
    request::strict_json_bounded,
    source_receipt::{
        parse_derivation_receipt, parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt,
        ByteCheck,
    },
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_NUMERIC_LEDGER_BYTES: usize = 2 * 1024 * 1024;
const MAX_TEXT: usize = 192 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn label(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Role {
    Length,
    Width,
    Height,
    ColumnPitch,
    ClearHeight,
    SlabThickness,
    ColumnCount,
    FloorCount,
    LevelCount,
    PortalFrameCount,
    PortalFramePitch,
    SupportHeight,
    RoofTerraceElevation,
    GlazingWidth,
    GlazingHeight,
    SlabLevelCount,
    BuildingDepth,
    StoreysBelowTerrace,
    InteriorStreetCount,
    FloorsServedPerInteriorStreet,
}
impl Role {
    fn key(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Width => "width",
            Self::Height => "height",
            Self::ColumnPitch => "column_pitch",
            Self::ClearHeight => "clear_height",
            Self::SlabThickness => "slab_thickness",
            Self::ColumnCount => "column_count",
            Self::FloorCount => "floor_count",
            Self::LevelCount => "level_count",
            Self::PortalFrameCount => "portal_frame_count",
            Self::PortalFramePitch => "portal_frame_pitch",
            Self::SupportHeight => "support_height",
            Self::RoofTerraceElevation => "roof_terrace_elevation",
            Self::GlazingWidth => "glazing_width",
            Self::GlazingHeight => "glazing_height",
            Self::SlabLevelCount => "slab_level_count",
            Self::BuildingDepth => "building_depth",
            Self::StoreysBelowTerrace => "storeys_below_terrace",
            Self::InteriorStreetCount => "interior_street_count",
            Self::FloorsServedPerInteriorStreet => "floors_served_per_interior_street",
        }
    }
    fn count(self) -> bool {
        matches!(
            self,
            Self::ColumnCount
                | Self::FloorCount
                | Self::LevelCount
                | Self::PortalFrameCount
                | Self::SlabLevelCount
                | Self::StoreysBelowTerrace
                | Self::InteriorStreetCount
                | Self::FloorsServedPerInteriorStreet
        )
    }
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum DecimalStyle {
    Dot,
    Comma,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    subject: String,
    sources: Vec<Source>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    receipt_json: String,
    text: String,
    subject: String,
    epoch: String,
    datum: String,
    decimal_style: DecimalStyle,
    #[serde(default)]
    parent_receipt_json: Option<String>,
    #[serde(default)]
    derivation_receipt_json: Option<String>,
}
#[derive(Serialize)]
struct Observation {
    source_id: String,
    source_sha256: String,
    subject: String,
    epoch: String,
    datum: String,
    role: Role,
    number_byte_span: [usize; 2],
    mention_byte_span: [usize; 2],
    raw_number: String,
    raw_unit: String,
    normalized_value: i64,
    normalized_unit: &'static str,
    precision_basis: &'static str,
    entity_scope_hint: &'static str,
    context_byte_span: [usize; 2],
    approximate_alternate_unit: Option<String>,
}
fn rational_value(
    raw: &str,
    style: DecimalStyle,
    unit: &str,
    is_count: bool,
) -> Option<(i64, i64, i64)> {
    let sep = match style {
        DecimalStyle::Dot => '.',
        DecimalStyle::Comma => ',',
    };
    if raw.contains(if sep == '.' { ',' } else { '.' })
        || raw.starts_with('-')
        || raw.starts_with('+')
    {
        return None;
    }
    let mut s = raw.split(sep);
    let whole = s.next()?;
    let fraction = s.next().unwrap_or("");
    if s.next().is_some()
        || whole.is_empty()
        || whole.len() > 9
        || fraction.len() > 6
        || (!whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit()))
        || raw.ends_with(sep)
    {
        return None;
    }
    if is_count && !fraction.is_empty() {
        return None;
    }
    let denom = 10i64.checked_pow(fraction.len() as u32)?;
    let n = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(denom)?
        .checked_add(if fraction.is_empty() {
            0
        } else {
            fraction.parse::<i64>().ok()?
        })?;
    let unit = unit.to_lowercase();
    let (factor, d) = if is_count {
        (1, 1)
    } else {
        match unit.as_str() {
            "mm" | "millimetre" | "millimetres" | "millimeter" | "millimeters" | "毫米" => (1, 1),
            "cm" | "centimetre" | "centimetres" | "centimeter" | "centimeters" | "厘米" => {
                (10, 1)
            }
            "m" | "metre" | "metres" | "meter" | "meters" | "mètre" | "mètres" | "米" => {
                (1000, 1)
            }
            "ft" | "foot" | "feet" | "英尺" => (3048, 10),
            "in" | "inch" | "inches" | "英寸" => (254, 10),
            _ => return None,
        }
    };
    let a = n.checked_mul(factor)?;
    let b = denom.checked_mul(d)?;
    Some((a, b, factor))
}
const SMALL_COUNTS: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const COUNT_TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
fn spelled_count(raw: &str) -> Option<i64> {
    let words = raw.to_ascii_lowercase().replace(['-', '‐', '‑'], " ");
    let items = words.split_ascii_whitespace().collect::<Vec<_>>();
    match items.as_slice() {
        [a] => SMALL_COUNTS
            .iter()
            .position(|s| s == a)
            .filter(|&n| n > 0)
            .map(|n| n as i64)
            .or_else(|| {
                COUNT_TENS
                    .iter()
                    .position(|s| s == a)
                    .map(|n| (n as i64 + 2) * 10)
            }),
        [a, b] => Some(
            (COUNT_TENS.iter().position(|s| s == a)? as i64 + 2) * 10
                + SMALL_COUNTS[1..10].iter().position(|s| s == b)? as i64
                + 1,
        ),
        _ => None,
    }
}
fn parse_value(raw: &str, style: DecimalStyle, unit: &str, is_count: bool) -> Option<i64> {
    if is_count && raw.chars().any(char::is_alphabetic) {
        return spelled_count(raw);
    }
    let (a, b, _) = rational_value(raw, style, unit, is_count)?;
    if a % b != 0 {
        return None;
    }
    let mm = a / b;
    if mm < 1 || mm > if is_count { 10000 } else { 1_000_000 } {
        return None;
    }
    Some(mm)
}
fn alternate_consistent(
    raw: &str,
    style: DecimalStyle,
    unit: &str,
    alt_raw: &str,
    alt_unit: &str,
) -> bool {
    let (Some((a, b, f)), Some((c, d, g))) = (
        rational_value(raw, style, unit, false),
        rational_value(alt_raw, style, alt_unit, false),
    ) else {
        return false;
    };
    // Intersect intervals implied by the last printed digit (not an accuracy certificate).
    let diff = (i128::from(a) * i128::from(d) - i128::from(c) * i128::from(b)).abs() * 2;
    diff <= i128::from(f) * i128::from(d) + i128::from(g) * i128::from(b)
}
fn invalid_context(text: &str, n: usize, u_end: usize) -> bool {
    let preceding = text[..n].trim_end();
    let tail = &text[u_end..];
    let first = tail.chars().next();
    // Explicit exponent / area / volume and numeric ranges cannot be length.
    let trailing_exp = matches!(first, Some('²' | '³' | '^' | '2' | '3'))
        || tail.trim_start().starts_with(['²', '³', '^']);
    let bad_prefix = preceding.ends_with([
        '+', '-', '−', '–', '—', '~', '＋', '－', '⁺', '⁻', '₊', '₋', '^', '/', '⁄', '÷', '×', '*',
        '负', '正',
    ]);
    let separated_decimal_or_ratio = preceding.ends_with(['.', ',', ':', '：'])
        && preceding[..preceding.len() - preceding.chars().last().unwrap().len_utf8()]
            .trim_end()
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_digit());
    let prev_word = preceding
        .split(|c: char| !c.is_alphabetic())
        .next_back()
        .unwrap_or("")
        .to_lowercase();
    let incompatible_word = matches!(
        prev_word.as_str(),
        "minus"
            | "negative"
            | "plus"
            | "moins"
            | "négatif"
            | "negatif"
            | "or"
            | "to"
            | "between"
            | "负"
            | "正"
    );
    let mut range_start = preceding.len().saturating_sub(96);
    while !preceding.is_char_boundary(range_start) {
        range_start += 1;
    }
    static RANGE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let between=RANGE.get_or_init(||Regex::new(r"(?i)\bbetween\s+[0-9]{1,9}(?:[.,][0-9]{1,6})?\s+(?:(?:mm|cm|m|feet|foot|inches|inch|meters?|metres?)\s+)?and$").expect("fixed range regex")).is_match(&preceding[range_start..]);
    trailing_exp || bad_prefix || separated_decimal_or_ratio || incompatible_word || between
}
fn entity_scope(
    text: &str,
    start: usize,
    role: Role,
    anchors: &[(Regex, &'static str)],
) -> (&'static str, [usize; 2]) {
    let mut lo = start.saturating_sub(192);
    while !text.is_char_boundary(lo) {
        lo += 1;
    }
    let mut hi = (start + 96).min(text.len());
    while !text.is_char_boundary(hi) {
        hi -= 1;
    }
    let scoped = match role {
        Role::StoreysBelowTerrace => Some("storeys_below_terrace_lexical_scope"),
        Role::InteriorStreetCount => Some("interior_street_lexical_scope"),
        Role::FloorsServedPerInteriorStreet => Some("interior_street_service_lexical_scope"),
        _ => None,
    };
    if let Some(scope) = scoped {
        return (scope, [lo, hi]);
    }
    if !matches!(
        role,
        Role::Length | Role::Width | Role::Height | Role::FloorCount | Role::LevelCount
    ) {
        return ("named_component_or_structural_lexical_role", [lo, hi]);
    }
    let prefix = &text[lo..start];
    let nearest = anchors
        .iter()
        .filter_map(|(r, scope)| r.find_iter(prefix).last().map(|m| (m.start(), *scope)))
        .max_by_key(|(i, _)| *i);
    // A nearest lexical noun is only a candidate scope, never semantic truth.
    (
        nearest.map_or("scope_unresolved", |(_, scope)| scope),
        [lo, hi],
    )
}
struct Pattern {
    role: Role,
    re: Regex,
}
fn patterns() -> Vec<Pattern> {
    // Do not match unlabelled triples or unlabelled standalone numbers.
    // Word boundaries block identifier suffixes; Chinese separate forms omit them.
    let num = r"(?P<num>[0-9]{1,9}(?:[.,][0-9]{1,6})?)";
    let unit = r"(?P<unit>millimetres?|millimeters?|centimetres?|centimeters?|metres?|meters?|mètres?|inches|inch|feet|foot|mm|cm|ft|in|m|毫米|厘米|英尺|英寸|米)";
    let alternate = format!(
        r"(?:\s*\(\s*{}\s*{}\s*\))?",
        num.replace("?P<num>", "?P<alt_num>"),
        unit.replace("?P<unit>", "?P<alt_unit>")
    );
    let mut out = Vec::new();
    let mut push = |role, re: String| {
        out.push(Pattern {
            role,
            re: Regex::new(&re).expect("fixed numeric pattern"),
        })
    };
    for (role, after, before) in [
        (
            Role::Length,
            r"long\b|de longueur\b|de long\b|长",
            r"\blength\b|\blongueur\b|建筑长度|总长",
        ),
        (
            Role::Width,
            r"wide\b|de largeur\b|de large\b|宽",
            r"\bwidth\b|\blargeur\b|建筑宽度|总宽",
        ),
        (
            Role::Height,
            r"high\b|de hauteur\b|de haut\b|高",
            r"\b(?:overall height|building height)\b|\bhauteur(?: totale)?\b|建筑高度|总高",
        ),
        (
            Role::ColumnPitch,
            r"column spacing\b|column pitch\b|柱距",
            r"\b(?:column spacing|column pitch)\b|柱距",
        ),
        (
            Role::ClearHeight,
            r"clear height\b|sous plafond\b|净高",
            r"\bclear height\b|hauteur sous plafond|净高",
        ),
        (
            Role::SlabThickness,
            r"slab thickness\b|板厚",
            r"\bslab thickness\b|板厚",
        ),
    ] {
        push(
            role,
            format!(r"(?i)(?:^|[^0-9A-Za-z.,+\-]){num}\s*{unit}{alternate}\.?\s*(?:{after})"),
        );
        push(
            role,
            format!(
                r"(?i)(?:{before})\s*(?:[:：=]|is\b|of\b|为|de\b)?\s*{num}\s*{unit}{alternate}(?:\b|$|[^0-9A-Za-z])"
            ),
        );
    }
    push(
        Role::PortalFramePitch,
        format!(
            r"(?i)\bportiques?\b[^.;!?]{{0,80}}?espac[ée]s?\s+de\s+{num}\s*{unit}(?:\b|$|[^0-9A-Za-z])"
        ),
    );
    push(
        Role::SupportHeight,
        format!(
            r"(?i)\b(?:pilotis|piliers?|pilliers?|columns?)\b\s+(?:de\s+)?{num}\s*{unit}\.?\s*(?:de haut\b|high\b|de hauteur\b)"
        ),
    );
    push(
        Role::RoofTerraceElevation,
        format!(r"(?i)\btoit[- ]terrasse\b\s+à\s+{num}\s*{unit}\.?\s*de hauteur\b"),
    );
    push(
        Role::GlazingWidth,
        format!(
            r"(?i)\b(?:vitrage|acristalamiento)\b\s+de\s+{num}\s*{unit}\.?\s*de\s*(?:largeur|ancho)\b"
        ),
    );
    push(
        Role::GlazingHeight,
        format!(
            r"(?i)\b(?:vitrage|acristalamiento)\b\s+de\s+[0-9]{{1,9}}(?:[.,][0-9]{{1,6}})?\s*m\.?\s*de\s*(?:largeur|ancho)\s*(?:et|y)\s*{num}\s*{unit}\.?\s*de\s*(?:hauteur|alto)\b"
        ),
    );
    // Same anchored glazing noun and explicit width/height grammar. Never
    // combine a separate room clearance or an unrelated window dimension.
    push(
        Role::GlazingWidth,
        format!(r"(?i)\b(?:glazing|glass\s+pane)\b\s*(?:is\s+)?{num}\s*{unit}\s+wide\b"),
    );
    push(
        Role::GlazingHeight,
        format!(
            r"(?i)\b(?:glazing|glass\s+pane)\b\s*(?:is\s+)?[0-9]{{1,9}}(?:[.,][0-9]{{1,6}})?\s*(?:millimetres?|millimeters?|centimetres?|centimeters?|metres?|meters?|mm|cm|m)\s+wide\s+and\s+{num}\s*{unit}\s+high\b"
        ),
    );
    push(
        Role::GlazingWidth,
        format!(r"玻璃(?:面板)?宽(?:度)?[:：]?\s*{num}\s*{unit}"),
    );
    push(
        Role::GlazingHeight,
        format!(
            r"玻璃(?:面板)?宽(?:度)?[:：]?\s*[0-9]{{1,9}}(?:[.,][0-9]{{1,6}})?\s*(?:毫米|厘米|米|mm|cm|m)\s*[、，,和及]\s*高(?:度)?[:：]?\s*{num}\s*{unit}"
        ),
    );
    push(
        Role::BuildingDepth,
        format!(
            r"(?i)\bbâtiment\b\s+mesure\s+[0-9]{{1,9}}(?:[.,][0-9]{{1,6}})?\s*m\.?\s*de\s*longueur\s*et\s*{num}\s*{unit}\.?\s*d['’]épaisseur\b"
        ),
    );
    let cardinal = format!(
        r"(?P<num>[0-9]{{1,9}}|(?:{})(?:(?:[ \t]+|[-‐‑])(?:{}))?|(?:{}))",
        COUNT_TENS.join("|"),
        SMALL_COUNTS[1..10].join("|"),
        SMALL_COUNTS[1..].join("|")
    );
    let street = r"(?:each[ \t]+interior[ \t]+street[ \t]+serves|interior[ \t]+streets[ \t]+which(?:,[ \t]*(?:given|because[ \t]+of|owing[ \t]+to)\b[^,;.!?\r\n]{1,144},)?[ \t]+each[ \t]+serve)";
    for (role, p) in [
        (
            Role::StoreysBelowTerrace,
            format!(
                r"(?i)\b{cardinal}(?:[ \t]+|[-‐‑])(?P<unit>storeys?|stor(?:y|ies))[ \t]+below[ \t]+(?:(?:the|a)[ \t]+)?(?:roof[ \t]+)?terrace\b"
            ),
        ),
        (
            Role::InteriorStreetCount,
            format!(r"(?i)\b{cardinal}[ \t]+(?P<unit>interior[ \t]+streets?)\b"),
        ),
        (
            Role::FloorsServedPerInteriorStreet,
            format!(r"(?i)\b{street}[ \t]+{cardinal}[ \t]+(?P<unit>floors?)\b"),
        ),
        (
            Role::PortalFrameCount,
            format!(
                r"(?i)\b{cardinal}[ \t]+(?P<unit>(?:concrete[ \t]+)?(?:portal|portico)[ \t]+frames?)\b"
            ),
        ),
    ] {
        push(role, p);
    }
    for (role, after) in [
        (
            Role::ColumnCount,
            r"columns?\b|pillars?\b|piliers?\b|pilliers?\b|poteaux\b|pilotis\b|柱",
        ),
        (
            Role::FloorCount,
            r"storeys?\b|stories\b|floors?\b|étages?\b|层",
        ),
        (Role::LevelCount, r"levels?\b|niveaux\b|niveau\b"),
        (
            Role::SlabLevelCount,
            r"niveaux\s+de\s+planchers\b|slab levels?\b",
        ),
        (
            Role::PortalFrameCount,
            r"(?:concrete[ \t]+)?(?:portal|portico)[ \t]+frames?\b|portiques?\b|门架",
        ),
    ] {
        push(
            role,
            format!(r"(?i)(?:^|[^0-9A-Za-z.,+\-]){num}\s*(?P<unit>{after})"),
        );
    }
    out
}
pub fn review_numeric_ledger(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_NUMERIC_LEDGER_BYTES)
        .map_err(|_| bad("strict numeric ledger request"))?;
    if !v.is_object()
        || !v["sources"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    {
        return Err(bad("named sources required"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid numeric evidence request"))?;
    if r.schema != "tomoai.reference-numeric-ledger/1"
        || !label(&r.subject, 256)
        || r.sources.is_empty()
        || r.sources.len() > 12
    {
        return Err(bad("ledger bounds"));
    }
    let ps = patterns();
    let anchors=[
        (Regex::new(r"(?i)\b(?:building|immeuble|bâtiment|édifice|parallélépipède|edificio)\b|整栋建筑|建筑物").unwrap(),"building_envelope_lexical_context"),
        (Regex::new(r"(?i)\b(?:appartement|cellule|room|unit|local|séjour|chambre|habitación)\b|房间|户型|住宅单元").unwrap(),"space_lexical_context"),
        (Regex::new(r"(?i)\b(?:piste de course|corridor|loggia|fenêtre|vitrage|terrasse|gymnase|pool|passage|rue)\b|跑道|走廊|窗").unwrap(),"feature_lexical_context"),
    ];
    let mut observations = Vec::new();
    let mut rejected = Vec::new();
    let mut ids = BTreeSet::new();
    for s in r.sources {
        if s.subject != r.subject
            || !label(&s.epoch, 128)
            || !label(&s.datum, 128)
            || s.text.is_empty()
            || s.text.len() > MAX_TEXT
        {
            return Err(bad("source scope or text bounds"));
        }
        let receipt = parse_source_receipt(&s.receipt_json)?;
        if !ids.insert(receipt.source_id.clone()) {
            return Err(bad("duplicate source ID"));
        }
        if !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..} if media_type=="text/plain")
        {
            return Err(bad("byte-bound UTF-8 plain text receipt required"));
        }
        if verify_supplied_bytes(&receipt, Some(s.text.as_bytes()))?
            != ByteCheck::ByteIdentityMatches
        {
            return Err(bad("text bytes do not bind receipt"));
        }
        let text_sha = digest(s.text.as_bytes());
        let basis = match (&s.parent_receipt_json, &s.derivation_receipt_json) {
            (None, None) => "reported_lexical_observation_direct_text",
            (Some(parent), Some(derivation)) => {
                let p = parse_source_receipt(parent)?;
                let d = parse_derivation_receipt(derivation, &p)?;
                if d.output_sha256 != text_sha || p.source_id == receipt.source_id {
                    return Err(bad("derivation output binding mismatch"));
                }
                "reported_lexical_observation_declared_derivative"
            }
            _ => return Err(bad("partial derivation provenance")),
        };
        let mut seen = BTreeSet::new();
        let scoped_floor_spans = ps
            .iter()
            .filter(|p| {
                matches!(
                    p.role,
                    Role::StoreysBelowTerrace | Role::FloorsServedPerInteriorStreet
                )
            })
            .flat_map(|p| {
                p.re.captures_iter(&s.text)
                    .filter_map(|v| v.name("num").map(|m| (m.start(), m.end())))
            })
            .collect::<BTreeSet<_>>();
        for pat in &ps {
            for c in pat.re.captures_iter(&s.text) {
                let n = c.name("num").unwrap();
                let u = c.name("unit").unwrap();
                let mention = c.get(0).unwrap();
                if pat.role == Role::FloorCount
                    && scoped_floor_spans.contains(&(n.start(), n.end()))
                {
                    continue;
                }
                if pat.role.count() {
                    let before = &s.text[..n.start()];
                    let preceding = before.trim_end();
                    if preceding.ends_with(['+', '-', '−', '–', '—', '~']) {
                        continue;
                    }
                    if preceding
                        .split(|c: char| !c.is_alphabetic())
                        .next_back()
                        .is_some_and(|x| {
                            matches!(
                                x.to_ascii_lowercase().as_str(),
                                "minus" | "negative" | "plus" | "or" | "to" | "between"
                            )
                        })
                    {
                        continue;
                    }
                    if before
                        .chars()
                        .last()
                        .is_some_and(|x| matches!(x, '.' | ',' | '+' | '-' | '−'))
                        && before
                            .trim_end_matches(['.', ',', '+', '-', '−'])
                            .chars()
                            .last()
                            .is_some_and(|x| x.is_ascii_digit())
                    {
                        continue;
                    }
                    if n.as_str().chars().any(char::is_alphabetic)
                        && before
                            .trim_end()
                            .split(|c: char| !c.is_alphabetic())
                            .next_back()
                            .is_some_and(|x| {
                                matches!(
                                    x.to_ascii_lowercase().as_str(),
                                    "hundred" | "thousand" | "million" | "and"
                                )
                            })
                    {
                        continue;
                    }
                }
                if !seen.insert((pat.role, n.start(), n.end())) {
                    continue;
                }
                if observations.len() + rejected.len() >= 2048 {
                    return Err(bad("numeric observation cap"));
                }
                let alternate = match (c.name("alt_num"), c.name("alt_unit")) {
                    (Some(an), Some(au))
                        if alternate_consistent(
                            n.as_str(),
                            s.decimal_style,
                            u.as_str(),
                            an.as_str(),
                            au.as_str(),
                        ) =>
                    {
                        Some(format!("{} {}", an.as_str(), au.as_str()))
                    }
                    (None, None) => None,
                    _ => {
                        rejected.push(json!({"source_id":receipt.source_id,"role":pat.role,"number_byte_span":[n.start(),n.end()],"reason":"conflicting_or_unreadable_alternate_unit"}));
                        continue;
                    }
                };
                if invalid_context(&s.text, n.start(), u.end()) {
                    rejected.push(json!({"source_id":receipt.source_id,"role":pat.role,"number_byte_span":[n.start(),n.end()],"reason":"range_or_non_length_context"}));
                    continue;
                }
                if let Some(value) =
                    parse_value(n.as_str(), s.decimal_style, u.as_str(), pat.role.count())
                {
                    let (scope, context) = entity_scope(&s.text, n.start(), pat.role, &anchors);
                    observations.push(Observation {
                        source_id: receipt.source_id.clone(),
                        source_sha256: text_sha.clone(),
                        subject: s.subject.clone(),
                        epoch: s.epoch.clone(),
                        datum: s.datum.clone(),
                        role: pat.role,
                        number_byte_span: [n.start(), n.end()],
                        mention_byte_span: [mention.start(), mention.end()],
                        raw_number: n.as_str().to_string(),
                        raw_unit: u.as_str().to_string(),
                        normalized_value: value,
                        normalized_unit: if pat.role.count() { "count" } else { "mm" },
                        precision_basis: basis,
                        entity_scope_hint: scope,
                        context_byte_span: context,
                        approximate_alternate_unit: alternate,
                    });
                } else {
                    rejected.push(json!({"source_id":receipt.source_id,"role":pat.role,"number_byte_span":[n.start(),n.end()],"reason":"unsupported_decimal_unit_or_bounds"}));
                }
            }
        }
    }
    let specific = observations
        .iter()
        .filter(|o| {
            matches!(
                o.role,
                Role::SupportHeight
                    | Role::RoofTerraceElevation
                    | Role::ClearHeight
                    | Role::SlabThickness
                    | Role::GlazingWidth
                    | Role::GlazingHeight
                    | Role::SlabLevelCount
                    | Role::BuildingDepth
            )
        })
        .map(|o| (o.source_id.clone(), o.number_byte_span))
        .collect::<BTreeSet<_>>();
    observations.retain(|o| {
        !matches!(
            o.role,
            Role::Height | Role::Width | Role::Length | Role::LevelCount
        ) || !specific.contains(&(o.source_id.clone(), o.number_byte_span))
    });
    observations.sort_by(|a, b| {
        (&a.source_id, a.number_byte_span, a.role).cmp(&(&b.source_id, b.number_byte_span, b.role))
    });
    let mut groups: BTreeMap<(Role, String, String, &'static str), BTreeMap<i64, Vec<usize>>> =
        BTreeMap::new();
    for (i, o) in observations.iter().enumerate() {
        groups
            .entry((
                o.role,
                o.epoch.clone(),
                o.datum.clone(),
                o.entity_scope_hint,
            ))
            .or_default()
            .entry(o.normalized_value)
            .or_default()
            .push(i);
    }
    let decisions=groups.into_iter().map(|((role,epoch,datum,scope),values)|json!({"role":role.key(),"epoch":epoch,"datum":datum,"entity_scope_hint":scope,"state":if values.len()==1{"reported_candidate"}else{"conflicting_reported_values"},"alternatives":values.into_iter().map(|(value,observation_indices)|json!({"normalized_value":value,"observation_indices":observation_indices})).collect::<Vec<_>>() })).collect::<Vec<_>>();
    let unobserved_roles = [
        Role::Length,
        Role::Width,
        Role::Height,
        Role::ColumnPitch,
        Role::ClearHeight,
        Role::SlabThickness,
        Role::ColumnCount,
        Role::FloorCount,
        Role::LevelCount,
        Role::PortalFrameCount,
        Role::PortalFramePitch,
        Role::SupportHeight,
        Role::RoofTerraceElevation,
        Role::GlazingWidth,
        Role::GlazingHeight,
        Role::SlabLevelCount,
        Role::BuildingDepth,
        Role::StoreysBelowTerrace,
        Role::InteriorStreetCount,
        Role::FloorsServedPerInteriorStreet,
    ]
    .into_iter()
    .filter(|role| !observations.iter().any(|o| o.role == *role))
    .map(Role::key)
    .collect::<Vec<_>>();
    Ok(
        json!({"schema":"tomoai.reference-numeric-ledger-report/1","subject":r.subject,"observations":observations,"rejected":rejected,"decisions":decisions,"unobserved_roles":unobserved_roles,"source_text_bytes_identity_verified":true,"parent_source_bytes_and_extraction_not_verified_by_this_core":true,"source_subject_epoch_and_datum_host_declared_not_verified":true,"role_matches_are_lexical_not_semantic_authority":true,"values_not_survey_certified":true,"execution_authorized":false,"actual_model_calls":0,"actual_network_calls":0}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameAuditRequest {
    schema: String,
    reference_session_json: String,
    ledger_json: String,
    selected_epoch: String,
    selected_datum: String,
}
fn check_field(
    report: &Value,
    field: &str,
    value: i64,
    role: &str,
    epoch: &str,
    datum: &str,
) -> Value {
    let matches = report["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| {
            x["role"] == role
                && x["epoch"] == epoch
                && x["datum"] == datum
                && (!matches!(role, "length" | "width")
                    || x["entity_scope_hint"] == "building_envelope_lexical_context")
        })
        .collect::<Vec<_>>();
    let alternatives = matches
        .iter()
        .flat_map(|x| {
            x["alternatives"].as_array().into_iter().flatten().map(|a| {
                let mut a = a.clone();
                a["entity_scope_hint"] = x["entity_scope_hint"].clone();
                a
            })
        })
        .collect::<Vec<_>>();
    let state = if alternatives.is_empty() {
        "unbound_assumption"
    } else if alternatives.len() != 1 {
        "conflicting_sources"
    } else if alternatives[0]["normalized_value"] == value {
        "matches_reported_candidate_not_verified"
    } else {
        "differs_from_reported_candidate"
    };
    json!({"field":field,"declared_model_value":value,"role":role,"state":state,"source_alternatives":alternatives})
}
/// Re-derive both input plans and source ledger, reporting which proposed
/// structural values lack/contradict selected nominal evidence. No silent
/// overwriting, redistribution, geometry generation or source-scope promotion.
pub fn audit_reference_frame(bytes: &[u8]) -> Result<Value> {
    const CAP: usize = 12 * 1024 * 1024;
    let v = strict_json_bounded(bytes, CAP).map_err(|_| bad("strict frame audit input"))?;
    if !v.is_object() {
        return Err(bad("named frame audit required"));
    }
    let q: FrameAuditRequest = serde_json::from_value(v).map_err(|_| bad("invalid frame audit"))?;
    if q.schema != "tomoai.reference-frame-numeric-audit/1"
        || !label(&q.selected_epoch, 128)
        || !label(&q.selected_datum, 128)
    {
        return Err(bad("frame audit scope"));
    }
    let ledger = review_numeric_ledger(q.ledger_json.as_bytes())?;
    let plan =
        crate::reference_session::plan_reference_session(q.reference_session_json.as_bytes())?;
    if plan["state"] != "partial_isolated_plan" {
        return Err(bad("frame requires valid explicit reference proposal"));
    }
    let session = strict_json_bounded(
        q.reference_session_json.as_bytes(),
        crate::reference_session::MAX_REFERENCE_SESSION_BYTES,
    )
    .map_err(|_| bad("invalid reference session"))?;
    if session["evidence"]["subject"] != ledger["subject"] {
        return Err(bad("reference subject differs from ledger declaration"));
    }
    let frame = &session["evidence"]["frame"];
    let f = |key: &str| {
        frame[key]
            .as_i64()
            .ok_or_else(|| bad("frame integer missing"))
    };
    let support = &frame["supports"];
    let sx = support["count_x"]
        .as_i64()
        .ok_or_else(|| bad("support count missing"))?;
    let sy = support["count_y"]
        .as_i64()
        .ok_or_else(|| bad("support count missing"))?;
    let columns = sx
        .checked_mul(sy)
        .ok_or_else(|| bad("support count overflow"))?;
    let pitch = support["pitch_x_mm"]
        .as_i64()
        .ok_or_else(|| bad("support pitch missing"))?;
    let epoch = &q.selected_epoch;
    let datum = &q.selected_datum;
    let mut fields = vec![
        check_field(
            &ledger,
            "frame.length_mm",
            f("length_mm")?,
            "length",
            epoch,
            datum,
        ),
        check_field(
            &ledger,
            "frame.depth_mm",
            f("depth_mm")?,
            "width",
            epoch,
            datum,
        ),
    ];
    // Declared roof-deck and individual structural counts/spacing use
    // different semantics from textual overall height/floor count/columns.
    // Report presence of candidate values without claiming equivalence.
    for (field, value, role) in [
        ("frame.roof_z_mm", f("roof_z_mm")?, "height"),
        (
            "frame.roof_deck_top_mm",
            f("roof_z_mm")? + f("roof_thickness_mm")?,
            "roof_terrace_elevation",
        ),
        (
            "frame.supports.height_mm",
            support["height_mm"]
                .as_i64()
                .ok_or_else(|| bad("support height missing"))?,
            "support_height",
        ),
        (
            "frame.supports.count_x_times_count_y",
            columns,
            "column_count",
        ),
        ("frame.supports.pitch_x_mm", pitch, "column_pitch"),
        (
            "frame.depth_mm_as_building_depth",
            f("depth_mm")?,
            "building_depth",
        ),
        (
            "frame.slab_elevations_as_level_count",
            frame["slab_elevations_mm"]
                .as_array()
                .ok_or_else(|| bad("slab levels missing"))?
                .len() as i64,
            "slab_level_count",
        ),
        ("frame.supports.count_x", sx, "portal_frame_count"),
        (
            "frame.supports.pitch_x_mm_as_portal_frame_spacing",
            pitch,
            "portal_frame_pitch",
        ),
        (
            "frame.slab_elevations_count",
            frame["slab_elevations_mm"]
                .as_array()
                .ok_or_else(|| bad("slab levels missing"))?
                .len() as i64,
            "floor_count",
        ),
        (
            "frame.slab_thickness_mm",
            f("slab_thickness_mm")?,
            "slab_thickness",
        ),
    ] {
        let mut row = check_field(&ledger, field, value, role, epoch, datum);
        if row["state"] != "unbound_assumption" {
            row["state"] = json!("requires_field_semantics_and_datum_binding");
        }
        fields.push(row);
    }
    let gaps = fields
        .iter()
        .filter(|x| x["state"] != "matches_reported_candidate_not_verified")
        .count();
    Ok(
        json!({"schema":"tomoai.reference-frame-numeric-audit-report/1","reference_input_sha256":digest(q.reference_session_json.as_bytes()),"ledger_input_sha256":digest(q.ledger_json.as_bytes()),"subject":ledger["subject"],"planned_component_count":plan["component_count"],"fields":fields,"unresolved_field_count":gaps,"scope_equivalence_host_declared_not_verified":true,"source_ledger":ledger,"geometry_changed":false,"execution_authorized":false,"requires_review_before_use":true}),
    )
}
