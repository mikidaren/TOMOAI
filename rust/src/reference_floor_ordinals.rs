//! Source-scoped floor ordinal statements: a floor index is not an elevation.
//! This carrier receives only rechecked acquisition artifacts and preserves
//! differing names, partial scope, conflicts and byte locations.
use crate::{
    public_source_acquisition::prepare_acquired_ledger,
    request::strict_json_bounded,
    source_receipt::parse_source_receipt,
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
const MAX_TEXT: usize = 192 * 1024;
const MAX_ROWS: usize = 128;
const MAX_ITEMS: usize = 32;
pub const MAX_INPUT: usize = 32 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    InteriorStreet,
    MixedService,
    RoofTerrace,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Scheme {
    Etage,
    Plancher,
    Programme,
    Floor,
    Level,
    ChineseFloor,
    ChineseRoofProgram,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    ExplicitList,
    PartialWithinEachFloor,
    OneReportedIndex,
}
#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
struct Token {
    index: u16,
    number_byte_span: [usize; 2],
}
#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
struct Row {
    role: Role,
    scheme: Scheme,
    coverage: Coverage,
    mention_byte_span: [usize; 2],
    list_byte_span: [usize; 2],
    indices: Vec<Token>,
    rejection: Option<&'static str>,
}
fn list(raw: &str, start: usize, chinese: bool) -> Option<Vec<Token>> {
    let mut tail = raw;
    let mut out: Vec<Token> = Vec::new();
    loop {
        let n = tail.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=3).contains(&n) || tail.starts_with('0') || out.len() >= MAX_ITEMS {
            return None;
        }
        let index = tail[..n].parse::<u16>().ok()?;
        if index > 512 || out.last().is_some_and(|t| t.index >= index) {
            return None;
        }
        let a = start + raw.len() - tail.len();
        out.push(Token {
            index,
            number_byte_span: [a, a + n],
        });
        tail = tail[n..].trim_start_matches([' ', '\t']);
        if tail.is_empty() {
            return Some(out);
        }
        let comma = if let Some(s) = tail.strip_prefix(',') {
            let t = s.trim_start_matches([' ', '\t']);
            if t.len() == s.len() {
                return None;
            }
            tail = t;
            true
        } else {
            false
        };
        if !comma && chinese {
            if let Some(s) = tail.strip_prefix(['、', '，', '和', '及', '与']) {
                tail = s.trim_start_matches([' ', '\t']);
                continue;
            }
            return None;
        }
        if let Some(s) = tail
            .strip_prefix("et ")
            .or_else(|| tail.strip_prefix("and "))
        {
            tail = s.trim_start_matches([' ', '\t']);
            if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
        } else if !comma {
            return None;
        }
    }
}
fn clause(s: &str) -> bool {
    let s = s.trim_end_matches([' ', '\t', '\r']);
    s.is_empty() || s.ends_with(['\n', '\u{c}', '.', '!', '?', '。', '！', '？'])
}
fn scan(text: &str) -> Result<Vec<Row>> {
    use {Coverage::*, Role::*, Scheme::*};
    if text.is_empty() || text.len() > MAX_TEXT {
        return Err(bad("ordinal text bounds"));
    }
    let specs = [
        (
            InteriorStreet,
            Etage,
            ExplicitList,
            r"(?i)Les rues intérieures sont aux étages[ \t]+(?P<q>[^.!?。！？\x0c\r\n]{1,192})\.",
        ),
        (
            InteriorStreet,
            Floor,
            ExplicitList,
            r"(?i)Interior streets are on floors[ \t]+(?P<q>[^.!?。！？\x0c\r\n]{1,192})\.",
        ),
        (
            InteriorStreet,
            ChineseFloor,
            ExplicitList,
            r"内街位于[ \t]*第?(?P<q>[^。！？\x0c\r\n]{1,192})层。",
        ),
        (
            MixedService,
            Plancher,
            PartialWithinEachFloor,
            r"(?i)Les (?P<a>[0-9]{1,3})me et (?P<b>[0-9]{1,3})me planchers sont, pour leur moitié, réservés à une grande coopérative\b",
        ),
        (
            MixedService,
            Floor,
            PartialWithinEachFloor,
            r"(?i)Floors (?P<q>[^.!?。！？\x0c\r\n]{1,192}) are partly reserved for shops\.",
        ),
        (
            MixedService,
            ChineseFloor,
            PartialWithinEachFloor,
            r"商业占第?(?P<q>[^。！？\x0c\r\n]{1,192})层的一部分。",
        ),
        (
            RoofTerrace,
            Plancher,
            OneReportedIndex,
            r"(?i)Le (?P<q>[0-9]{1,3})me plancher forme toit-terrasse\b",
        ),
        (
            RoofTerrace,
            Programme,
            OneReportedIndex,
            r"(?i)\bjusqu’au toit-terrasse, niveau (?P<q>[0-9]{1,3}),",
        ),
        (
            RoofTerrace,
            Level,
            OneReportedIndex,
            r"(?i)The roof terrace is at level (?P<q>[0-9]{1,3})\.",
        ),
        (
            RoofTerrace,
            ChineseRoofProgram,
            OneReportedIndex,
            r"屋顶设施编号[：:][ \t]*(?P<q>[0-9]{1,3})为屋顶露台。",
        ),
    ];
    let mut out = Vec::new();
    for (role, scheme, coverage, pat) in specs {
        let re = Regex::new(pat).map_err(|_| bad("ordinal grammar"))?;
        for c in re.captures_iter(text) {
            let m = c.get(0).unwrap();
            if scheme != Programme && !clause(&text[..m.start()]) {
                continue;
            }
            if m.as_str().ends_with('.')
                && text[m.end()..]
                    .chars()
                    .next()
                    .is_some_and(|x| !x.is_whitespace())
            {
                continue;
            }
            if out.len() >= MAX_ROWS {
                return Err(bad("ordinal observation cap"));
            }
            let (range, indices) = if let Some(q) = c.name("q") {
                let leading = q.as_str().len() - q.as_str().trim_start_matches([' ', '\t']).len();
                let s = q.as_str().trim_matches([' ', '\t']);
                (
                    [q.start(), q.end()],
                    list(
                        s,
                        q.start() + leading,
                        matches!(scheme, ChineseFloor | ChineseRoofProgram),
                    ),
                )
            } else {
                let a = c.name("a").unwrap();
                let b = c.name("b").unwrap();
                let values = list(a.as_str(), a.start(), false)
                    .zip(list(b.as_str(), b.start(), false))
                    .and_then(|(mut a, b)| {
                        (a[0].index < b[0].index).then(|| {
                            a.extend(b);
                            a
                        })
                    });
                ([a.start(), b.end()], values)
            };
            let indices = indices.filter(|x| coverage != OneReportedIndex || x.len() == 1);
            out.push(Row {
                role,
                scheme,
                coverage,
                mention_byte_span: [m.start(), m.end()],
                list_byte_span: range,
                rejection: indices
                    .is_none()
                    .then_some("malformed_or_ambiguous_ordinal_list"),
                indices: indices.unwrap_or_default(),
            });
        }
    }
    out.sort_by_key(|r| r.mention_byte_span);
    Ok(out)
}
pub fn review_acquired_floor_ordinals(bytes: &[u8], root: &Path) -> Result<Value> {
    let l = prepare_acquired_ledger(bytes, root)?;
    let raw = l["ledger_input_json"]
        .as_str()
        .ok_or_else(|| bad("source ledger original required"))?;
    let v = strict_json_bounded(
        raw.as_bytes(),
        crate::reference_numeric_ledger::MAX_NUMERIC_LEDGER_BYTES,
    )
    .map_err(|_| bad("source ledger decode"))?;
    let mut reports = Vec::new();
    for s in v["sources"].as_array().ok_or_else(|| bad("source rows"))? {
        let receipt = parse_source_receipt(
            s["receipt_json"]
                .as_str()
                .ok_or_else(|| bad("source receipt"))?,
        )?;
        let t = s["text"].as_str().ok_or_else(|| bad("source text"))?;
        let rows = scan(t)?;
        let mut groups: BTreeMap<(Role, Scheme, Coverage), BTreeSet<Vec<u16>>> = BTreeMap::new();
        for row in &rows {
            if row.rejection.is_none() {
                groups
                    .entry((row.role, row.scheme, row.coverage))
                    .or_default()
                    .insert(row.indices.iter().map(|t| t.index).collect());
            }
        }
        let decisions=groups.iter().map(|((role,scheme,coverage),values)|json!({"role":role,"scheme":scheme,"coverage":coverage,"reported_lists":values,
            "state":if values.len()>1{"conflict_preserve_all"}else{"same_source_lexical_statement_only"}})).collect::<Vec<_>>();
        let roof_schemes = groups
            .keys()
            .filter(|(role, _, _)| *role == Role::RoofTerrace)
            .map(|(_, scheme, _)| *scheme)
            .collect::<BTreeSet<_>>();
        reports.push(json!({"source_id":receipt.source_id,"source_receipt":receipt.acquisition,
            "source_subject":s["subject"],"epoch":s["epoch"],"datum":s["datum"],"section_scope_not_verified":true,
            "rows":rows,"within_source_scheme_decisions":decisions,"roof_index_schemes_separate":roof_schemes.len()>1}));
    }
    Ok(
        json!({"schema":"tomoai.reference-floor-ordinal-review/1","state":"source_scoped_ordinal_lexical_observations",
        "ledger_input_sha256":l["ledger_input_sha256"],"sources":reports,"cross_source_lists_never_automatically_merged":true,
        "physical_elevations_derived":false,"cross_scheme_mapping_verified":false,"actual_geometry_generated":false,
        "execution_authorized":false,"actual_network_calls":0,"actual_model_calls":0}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn accepted(t: &str) -> Vec<Row> {
        scan(t)
            .unwrap()
            .into_iter()
            .filter(|r| r.rejection.is_none())
            .collect()
    }
    #[test]
    fn ordinal_lists_are_strict_and_schemes_distinct() {
        for s in [
            "Interior streets are on floors 2, 5 and 7.",
            "Les rues intérieures sont aux étages 2, 5, et 7.",
            "内街位于第2、5、7层。",
        ] {
            let a = accepted(s);
            assert_eq!(a.len(), 1, "{s}");
            assert_eq!(
                a[0].indices.iter().map(|x| x.index).collect::<Vec<_>>(),
                vec![2, 5, 7]
            );
            for x in &a[0].indices {
                assert_eq!(
                    s[x.number_byte_span[0]..x.number_byte_span[1]]
                        .parse::<u16>()
                        .unwrap(),
                    x.index
                );
            }
        }
        for s in [
            "Interior streets are on floors 2, 5.5.",
            "Interior streets are on floors 2, 5 m².",
            "Interior streets are on floors 2 5.",
            "Interior streets are on floors 2,5.",
            "Interior streets are on floors 5, 2.",
            "Interior streets are on floors 2, 2.",
            "Interior streets are on floors 2-5.",
            "It is false that Interior streets are on floors 2, 5.",
            "内街位于第2、2层。",
        ] {
            assert!(accepted(s).is_empty(), "{s}");
        }
        let s="Le 18me plancher forme toit-terrasse.\nOn monte jusqu’au toit-terrasse, niveau 20, où il y a une terrasse.";
        let a = accepted(s);
        assert_eq!(a.len(), 2);
        assert_ne!(a[0].scheme, a[1].scheme);
    }
}
