//! Public-reference discovery. The Rust planning stage is local and emits a
//! minimal disclosure manifest. A separate operator-only pinned carrier can
//! actually query an exact public Wikimedia endpoint without API credentials.
//! Candidates are search leads, not authenticated building dimensions.
use crate::{
    ask::{ask, AskOutcome},
    goal::{BudgetProfile, GoalKind, GoalSource},
    goal_planner::GoalClarification,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};
pub const MAX_DISCOVERY_INPUT: usize = 32 * 1024;
const MAX_RESPONSE: usize = 256 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    prompt: String,
    #[serde(default)]
    public_subject: Option<String>,
    #[serde(default)]
    language: Option<Language>,
    // The research session may opt in after the operator enables public
    // research. This only permits preparing a disclosure; transport still
    // separately requires approval of the resulting exact manifest digest.
    #[serde(default)]
    allow_named_public_fallback: bool,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Language {
    Zh,
    En,
    Fr,
}
impl Language {
    fn label(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
            Self::Fr => "fr",
        }
    }
}
#[derive(Serialize)]
struct Manifest {
    schema: &'static str,
    provider: &'static str,
    language: Language,
    public_query: String,
    limit: u8,
    max_response_bytes: usize,
    timeout_seconds: u8,
    endpoint: String,
}
fn public_label(s: &str) -> bool {
    let t = s.trim();
    if [
        "我的项目",
        "我们的项目",
        "私有项目",
        "内部项目",
        "私人",
        "我司",
        "本项目",
        "我的住宅",
        "具体地址",
        "身份证",
        "联系方式",
        "以及",
        "、",
        "分别",
        "公寓和",
        "教堂和",
        "大厦和",
        " and ",
        " my project",
        "our project",
    ]
    .iter()
    .any(|needle| t.to_lowercase().contains(needle))
    {
        return false;
    }
    (2..=96).contains(&t.chars().count())
        && t.len() <= 384
        && !t.chars().any(char::is_control)
        && !t.contains(['@', '/', '\\', '?', '#', '&', '<', '>', '{', '}', ':', '\n'])
        && ![
            "这栋建筑",
            "这座建筑",
            "这个建筑",
            "这个楼",
            "参考图",
            "图2",
            "图一",
            "图二",
            "建筑",
            "一栋建筑",
            "这张图",
            "this building",
            "the building",
            "this reference",
            "my project",
            "我的项目",
        ]
        .iter()
        .any(|a| t.eq_ignore_ascii_case(a))
}
fn extract_subject(prompt: &str) -> Option<String> {
    let patterns = [
        r"(?:把|将)\s*(?P<name>[^，。；！？,;]{2,48}?)\s*(?:建成|做成|重建为|还原为)",
        r"(?:做一个|做一栋|建一个|重建|复原|还原)\s*(?P<name>[^，。；！？,;]{2,48}?)\s*(?:的(?:精确|详细|精细|三维|完整|可编辑)?(?:建筑)?(?:建模|模型)|(?:，|。|$))",
        r"(?i)\b(?:reconstruct|rebuild|model)\s+(?:the\s+)?(?P<name>[^,;.!?]{2,80}?)\s+(?:using|from|with)\s+(?:public|online|web)",
    ];
    for p in patterns {
        let re = Regex::new(p).expect("fixed public subject pattern");
        if let Some(c) = re.captures(prompt) {
            let name = c.name("name").unwrap().as_str().trim();
            if public_label(name) {
                return Some(name.to_string());
            }
        }
    }
    None
}
/// A narrow rescue for a named public reference wish; not a general intent
/// reclassification, and not permission to send a prompt, private input, or URL.
pub(crate) fn named_public_subject_fallback(prompt: &str) -> Option<String> {
    let concept_route = match ask(prompt).outcome {
        AskOutcome::GoalClarify {
            candidate: None,
            fields,
            ..
        } if fields.as_slice() == [GoalClarification::GoalKind] => false,
        AskOutcome::ConceptDraftIntake { .. }
            if crate::agent_loop::explicit_researched_assumption_goal(prompt) =>
        {
            true
        }
        _ => return None,
    };
    let normalized: String = prompt
        .chars()
        .map(|c| match c as u32 {
            0xff01..=0xff5e => char::from_u32(c as u32 - 0xfee0).unwrap(),
            0x3000 => ' ',
            _ => c,
        })
        .collect();
    if !safe_named_prompt(&normalized, concept_route) {
        return None;
    }
    let chinese =
        Regex::new(r"(?:做成|建成|重建为|还原为|复原为).*模型").expect("fixed modeling wish");
    if chinese.is_match(&normalized) {
        let name = extract_subject(&normalized)?;
        if named_chinese_building(&name) {
            return Some(name);
        }
    }
    let english = Regex::new(concat!(
        r"\b(?i:reconstruct|rebuild|model)\s+(?:(?i:the)\s+)?",
        r"(?P<name>[A-Z][A-Za-zÀ-ÿ'’.-]+(?:\s+[A-Z][A-Za-zÀ-ÿ'’.-]+){1,7})",
        r"\s+(?i:as|into|in)\s+(?:\w+\s+){0,5}(?i:model|3d)\b"
    ))
    .expect("fixed named English building wish");
    let name = english.captures(&normalized)?.name("name")?.as_str();
    let building_word = [
        "House",
        "Museum",
        "Library",
        "Gallery",
        "Villa",
        "Cathedral",
        "Church",
        "Palace",
        "Tower",
        "Bridge",
        "Station",
        "Hall",
    ];
    (public_label(name) && name.split_whitespace().any(|s| building_word.contains(&s)))
        .then(|| name.to_owned())
}

/// A slash between architecture terms in a natural descriptive phrase is not
/// a file locator. Only these complete noun-pair + descriptor phrases are
/// exempt from the slash check. Actual subject labels still reject slashes,
/// all other privacy checks stay unchanged, and the original prompt is kept.
fn has_path_like_slash(input: &str) -> bool {
    if !input.contains('/') {
        return false;
    }
    static PAIR: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let pairs = PAIR.get_or_init(|| Regex::new(concat!(
        r"(?i)(?:^|[\s,;.!?])",
        r"(?:window|door|panel|frame|wall|floor|slab|roof|facade|façade|column|beam|glass|glazing|core|cladding|balcony|screen|louver|canopy)s?",
        r"[ ]*/[ ]*",
        r"(?:window|door|panel|frame|wall|floor|slab|roof|facade|façade|column|beam|glass|glazing|core|cladding|balcony|screen|louver|canopy)s?",
        r"[ ]+(?:proportions?|dimensions?|widths?|heights?|thickness(?:es)?|spacing|rhythm|patterns?|materials?|colou?rs?|details?|layout|alignment|joints?|connections?|openings?|profiles?|bands?|transitions?)\b"
    )).expect("fixed architecture descriptor phrase"));
    // Never rewrite actual source/prompt bytes. Count every slash; exempt
    // only a complete phrase ending at natural punctuation or whitespace.
    // A path-like extension immediately after its descriptor is not a phrase.
    static FILE_HINT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    if FILE_HINT
        .get_or_init(|| {
            Regex::new(r"(?i)\b(?:file|folder|directory|path|filename|url)\b|文件|文件夹|目录|路径")
                .unwrap()
        })
        .is_match(input)
    {
        return true;
    }
    let admitted: usize = pairs
        .find_iter(input)
        .filter(|m| {
            let suffix = &input[m.end()..];
            !suffix.starts_with('.') || suffix[1..].chars().next().is_none_or(char::is_whitespace)
        })
        .map(|m| m.as_str().bytes().filter(|b| *b == b'/').count())
        .sum();
    admitted != input.bytes().filter(|b| *b == b'/').count()
}

fn safe_named_prompt(normalized: &str, concept_route: bool) -> bool {
    let lower = normalized.to_lowercase();
    if crate::agent_loop::hard_field_measurement(&lower)
        || crate::agent_loop::forbids_concept_assumptions(&lower)
    {
        return false;
    }
    if concept_route && Regex::new(r"(?i)虚构|假想|自行创作|自创|拟建|新建|未公开|内部|不对外|涉密|住址|住宅地址|(?-u:\b)(?:fictional|imaginary|invented|hypothetical|proposed|newly\s+designed|non[- ]public|not\s+public|undisclosed)(?-u:\b)").expect("new concept public name guard").is_match(&normalized) {
        return false;
    }
    let unsafe_input = Regex::new(concat!(
        r"(?i)[\\@#:%]|私人|私有|私密|非公开|保密|自己家|我家|朋友|客户|甲方|我司|",
        r"这[张幅套份个栋座]|附件|随附|上传|参考图|图[0-9一二三四]|我发的|我给的|本地|现有工程|我的|我们的|",
        r"图纸|不(?:要|得|允许|可|用)?(?:联网|上网|搜索|检索)|离线|仅本地|禁止联网|",
        r"(?-u:\b)(?:cad|dwg|dxf|ifc|pdf|bim|osm|private|confidential|attachment|attached|upload|local|offline|my|our|client|internal|existing project)(?-u:\b)|",
        r"\b(?:do not|don't|never|without)\s+(?:search|browse|look up|use the (?:internet|web))\b|",
        r"(?:门牌|地址|电话|密码|密钥|令牌)|\d+\s*(?:号|室|单元)"
    ))
    .expect("fixed private-input guard");
    if unsafe_input.is_match(normalized) || has_path_like_slash(normalized) {
        return false;
    }
    true
}
fn named_chinese_building(name: &str) -> bool {
    let named_architecture = Regex::new(concat!(
        r"(?i)(?:住宅|公寓|博物馆|图书馆|美术馆|纪念馆|音乐厅|歌剧院|教堂|别墅|",
        r"宫殿|大楼|大厦|车站|体育馆|体育场|馆|宫|塔|桥)$"
    ))
    .expect("fixed building-name suffix");
    let Some(suffix) = named_architecture.find(name) else {
        return false;
    };
    let prefix = name[..suffix.start()].trim();
    prefix.chars().count() >= 2
        && ![
            "这个", "这座", "这栋", "那座", "那栋", "一个", "一座", "一栋", "某座", "某栋", "附近",
            "现有", "参考", "示例",
        ]
        .iter()
        .any(|s| prefix.starts_with(s))
        && !Regex::new(r"(?:18|19|20)\d{2}年")
            .unwrap()
            .replace_all(name, "")
            .chars()
            .any(|c| c.is_numeric())
        && !Regex::new(r"(?:住宅|公寓|馆|院|教堂|别墅|宫|楼|厦|塔|桥)[和与或及]")
            .expect("fixed multiple-building guard")
            .is_match(name)
}

const PUBLIC_SUBJECT_QUESTION: &str =
    "请说明要查找的公开建筑名称；如果同名，请补充所在城市或国家。";
pub(crate) fn natural_research_clause(c: &str) -> bool {
    use std::sync::OnceLock;
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:请你|请帮我|请|帮我|给我)?\s*(?:(?:上网|网上|联网)\s*(?:查找|搜索|搜寻|搜集|收集|检索|查询|找|查|搜)(?:一些|些|相关)?\s*(?:公开)?(?:建筑)?(?:资料|信息)?|(?:查找|搜索|搜寻|搜集|收集|检索|查询|查|搜)\s*(?:一些|相关)?公开(?:建筑)?(?:(?:可信|可靠|建筑|真实|实景|公开)(?:的)?){0,5}(?:资料|信息|照片|图片)(?:(?:和|与|及|以及)(?:公开|建筑)?(?:资料|信息|照片|图片|图纸))?)$").expect("public research clause")).is_match(c.trim())
}
fn asks_natural_research(prompt: &str) -> bool {
    prompt
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
        .any(natural_research_clause)
}
fn generic_public_name(name: &str) -> bool {
    [
        "市立图书馆",
        "中央图书馆",
        "公共图书馆",
        "国家图书馆",
        "市图书馆",
        "社区图书馆",
        "大学图书馆",
        "市立博物馆",
        "市立美术馆",
        "中央车站",
    ]
    .contains(&name)
}

pub(crate) fn relaxed_reference_fidelity_clause(clause: &str) -> bool {
    static RELAXED: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RELAXED
        .get_or_init(|| {
            Regex::new(
                r"^(?:不要求|不需要|无需)(?:测绘级)?(?:一比一|精确复原|精确还原|测绘级精度|1:1)$",
            )
            .unwrap()
        })
        .is_match(clause.trim())
}

pub(crate) fn public_media_reference_clause(clause: &str) -> bool {
    static MEDIA: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    MEDIA.get_or_init(|| Regex::new(r"^(?:请)?(?:以|用|参考|参照)(?:(?:公开|真实|实体|实景|可信|可靠|可用|建筑)(?:的)?){0,6}(?:照片|图片)(?:(?:和|与|及|以及)(?:(?:公开|可用|已公开|建筑)(?:的)?){0,4}(?:图纸|资料|照片|图片))?(?:仅|只)?(?:为(?:主要)?参考|作为(?:主要)?参考|作参考|用作参考)?$").unwrap()).is_match(clause.trim())
}

/// Explicit named public research intent, not an authorization. Subject can
/// occur in the research clause rather than be repeated in the output clause.
fn named_research_capture(clause: &str) -> Option<String> {
    static NAMED: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re=NAMED.get_or_init(||Regex::new(r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:(?:上网|网上|联网)\s*)?(?:查找|搜索|搜寻|搜集|收集|检索|查询|找|查|搜)(?:一下)?\s*(?P<name>[^，。；！？,;]{2,48}?)的(?P<media>(?:(?:可信|可靠|可用|公开|相关|建筑|真实|实景|实体)(?:的)?){1,6}(?:照片|图片|资料|信息|图纸)(?:(?:和|与|及|以及)(?:(?:公开|可用|相关|建筑)(?:的)?){0,4}(?:照片|图片|资料|信息|图纸)){0,2})$").unwrap());
    let cap = re.captures(clause.trim())?;
    cap.name("media")?
        .as_str()
        .contains("公开")
        .then(|| cap.name("name").unwrap().as_str().trim().to_owned())
}
fn valid_named_subject(name: &str) -> bool {
    public_label(name)
        && named_chinese_building(name)
        && !generic_public_name(name)
        && !["某", "任意", "一个", "一所", "这所", "那所", "另一座"]
            .iter()
            .any(|s| name.starts_with(s))
}
pub(crate) fn public_named_research_clause(clause: &str) -> Option<String> {
    named_research_capture(clause).filter(|name| valid_named_subject(name))
}

pub(crate) fn public_dimension_assumption_clause(clause: &str) -> bool {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:若|如果)?(?:公开)?(?:图纸|尺寸|资料)(?:(?:或|和|与|及)(?:图纸|尺寸|资料))?(?:欠缺|不足|缺失|不全|不完整)时?(?:可|可以|允许)(?:采用|使用|作出)(?:(?:明确|合理|有依据|可调|可调整|概念)(?:的)?){1,6}假设$").unwrap()).is_match(clause.trim())
}

pub(crate) fn public_visual_search_clause(clause: &str) -> bool {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:请)?(?:自主|自行)?(?:搜图|搜索公开(?:照片|图片)|查找公开(?:照片|图片))$")
            .unwrap()
    })
    .is_match(clause.trim())
}
/// Whole-clause permission to use actually acquired public materials if
/// photographs are insufficient. No source-free default and no write grant.
pub(crate) fn photo_fallback_reference_clause(clause: &str) -> bool {
    static FALLBACK: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    FALLBACK.get_or_init(||Regex::new(r"^(?:若|如果)?(?:(?:公开|实景)?(?:照片|图片)(?:不足|不齐|不全|缺失|不完整|难以获得|没有找到)|(?:没有|缺少|找不到)(?:足够的|可用的)?(?:公开|实景)?(?:照片|图片))(?:时)?(?:也|仍)?(?:可以|允许|可)(?:先)?(?:按|依据|根据)(?:实际(?:取得|获得|找到)的?|已(?:取得|获得|找到)的?)公开(?:资料|文献|来源|证据)(?:先)?(?:完成|制作|生成|做|建立)(?:一个|一份|一套)?(?:可调|可编辑|可调整)(?:的)?(?:概念)?(?:建筑)?(?:草案|模型)$").unwrap()).is_match(clause.trim())
}

// A named reference can be a proper name without a building-category suffix.
// This is a query hypothesis under an explicit public/editable modeling wish,
// never an independently verified identity. Parentheses are an alias only
// when explicitly supplied in the same literal label.
fn host_literal_name(name: &str) -> bool {
    public_label(name)
        && !generic_public_name(name)
        && ![
            "建筑",
            "住宅",
            "公寓",
            "大楼",
            "大厦",
            "博物馆",
            "图书馆",
            "音乐厅",
            "歌剧院",
            "塔",
            "桥",
            "模型",
            "项目",
            "场馆",
        ]
        .contains(&name)
        && ![
            "某",
            "任意",
            "一个",
            "一所",
            "一座",
            "一栋",
            "这个",
            "这座",
            "这栋",
            "这所",
            "那座",
            "那栋",
            "那所",
            "另一座",
            "附近",
            "参考",
            "示例",
            "达到",
            "满足",
            "符合",
            "包含",
            "具备",
            "体现",
            "按照",
            "根据",
            "高质量",
            "完整",
            "初步设计",
        ]
        .iter()
        .any(|p| name.starts_with(p))
        && !["同时", "分别", "另一个", "另一栋", "并且"]
            .iter()
            .any(|p| name.contains(p))
        && name.chars().all(|c| {
            c.is_alphanumeric()
                || c.is_whitespace()
                || matches!(c, '·' | '-' | '—' | '_' | '.' | '’' | '\'')
        })
}
fn host_alias_parts(name: &str) -> Option<(&str, &str)> {
    let (primary, alias) = name.split_once('(')?;
    let alias = alias.strip_suffix(')')?.trim();
    let primary = primary.trim();
    (host_literal_name(primary) && host_literal_name(alias)).then_some((primary, alias))
}
fn host_literal_subject(name: &str) -> bool {
    valid_named_subject(name) || host_literal_name(name) || host_alias_parts(name).is_some()
}
/// Flexible subject hypothesis only for host-authorized public concept research.
/// Separate the literal named search subject from free-form architectural wishes;
/// no photo, registry, survey, identity or execution authority is inferred.
pub(crate) fn host_public_concept_subject(prompt: &str) -> Option<String> {
    use std::sync::OnceLock;
    static PUBLIC: OnceLock<Regex> = OnceLock::new();
    static CREATE: OnceLock<Regex> = OnceLock::new();
    static CONCEPT: OnceLock<Regex> = OnceLock::new();
    static PRIVATE: OnceLock<Regex> = OnceLock::new();
    static NEGATIVE: OnceLock<Regex> = OnceLock::new();
    static RELAXED: OnceLock<Regex> = OnceLock::new();
    static STRICT: OnceLock<Regex> = OnceLock::new();
    static TARGET: OnceLock<Regex> = OnceLock::new();
    static OBJECT: OnceLock<Regex> = OnceLock::new();
    static DIMENSION_FALLBACK: OnceLock<Regex> = OnceLock::new();
    static EDITABLE_MODEL: OnceLock<Regex> = OnceLock::new();
    let norm: String = prompt
        .chars()
        .map(|c| match c as u32 {
            0xff01..=0xff5e => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            0x3000 => ' ',
            _ => c,
        })
        .collect();
    if norm.len() > 8192
        || crate::goal_planner::explicitly_offline(&norm)
        || crate::agent_loop::hard_field_measurement(&norm)
        || crate::agent_loop::forbids_concept_assumptions(&norm)
    {
        return None;
    }
    let clauses = norm
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect::<Vec<_>>();
    // Explicitly choosing adjustable assumptions for unavailable dimensions
    // also defines a conceptual design scope; "概念" is not a required word.
    let dimension_fallback = DIMENSION_FALLBACK.get_or_init(||Regex::new(
        r"^(?:若|如果)?(?:(?:公开)?(?:资料|图纸)(?:中)?(?:没有|缺少|缺乏|不含|未提供)(?:准确|明确|精确|实测)?尺寸|(?:缺少|缺乏|没有|未取得)(?:准确|明确|精确|实测)?尺寸|(?:准确|明确|精确)?尺寸(?:缺失|不足|不全|不完整))(?:时)?(?:可|可以|允许)?(?:采用|使用|作出|做出)(?:(?:明确|合理|有依据|可调|可调整|概念)(?:的)?){1,6}假设$"
    ).unwrap());
    let explicit_assumptions = clauses
        .iter()
        .any(|c| dimension_fallback.is_match(c) || public_dimension_assumption_clause(c));
    let explicit_editable_output = clauses.iter().any(|c| EDITABLE_MODEL.get_or_init(|| Regex::new(
        r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:做|创建|制作|建立|生成|搭建|设计|建模|重建|还原)[^，。；！？,;]{0,64}(?:可编辑|可调|可调整)(?:的)?(?:(?:原生|精确|建筑|三维|完整|参数化|概念)(?:的)?){0,5}(?:模型|草案)$"
    ).unwrap()).is_match(c));
    // An explicitly public research request and a positively requested editable
    // architectural concept may contain optional drawings, multi-view directions,
    // appearance priorities and arbitrary descriptive clauses.
    if !PUBLIC.get_or_init(||Regex::new(r"(?i)(?:搜索|搜集|搜寻|收集|查找|检索|查询|查阅|上网|网上|联网|搜图)[^。！？；;!?]{0,64}(?:公开|网上|网络)|(?:公开|网上|网络)[^。！？；;!?]{0,32}(?:搜索|检索|查找|搜集|资料|照片|图片)|\b(?:search|research|browse|find)\b[^.!?;]{0,80}\b(?:public|online|web)\b").unwrap()).is_match(&norm)
        || !CREATE.get_or_init(||Regex::new(r"(?i)做|创建|制作|建立|设计|建模|生成|搭建|还原|重建|\b(?:make|create|build|model|design|generate|reconstruct)\b").unwrap()).is_match(&norm)
        || (!CONCEPT.get_or_init(||Regex::new(r"(?i)概念(?:建筑)?(?:模型|草案|设计)|概念假设|\bconcept(?:ual)?\s+(?:building\s+)?(?:model|draft|design)\b").unwrap()).is_match(&norm) && !(explicit_assumptions && explicit_editable_output))
        || !Regex::new(r"(?i)可编辑|可调|可调整|原生(?:精确|几何|模型)|\b(?:editable|adjustable|native)\b").unwrap().is_match(&norm)
    {return None;}
    // The host's text disclosure is not permission for private attachments,
    // local projects, addresses, credentials or conflicting exact reconstruction.
    if has_path_like_slash(&norm) || PRIVATE.get_or_init(||Regex::new(r"(?i)[\\@#%]|私人|私有|私密|非公开|未公开|内部资料|保密|涉密|自己家|我家|朋友|客户|甲方|我司|附件|随附|上传|我发的|我给的|我的|我们的|本地文件|本地图|现有(?:工程|项目|模型|设计|方案)|当前(?:工程|项目|模型|设计|方案)|覆盖|提交项目|门牌|住址|电话|密码|密钥|令牌|\d+\s*(?:号|室|单元)|\b(?:private|confidential|attachment|attached|upload|local file|offline|my|our|client|internal|existing project|current project|overwrite|commit)\b").unwrap()).is_match(&norm)
        || NEGATIVE.get_or_init(||Regex::new(r"(?i)(?:不要|不做|不接受|拒绝|不允许|禁止|不需要)[^，。；,;]{0,8}(?:概念|假设)|虚构|假想|未公开|拟建|\b(?:no concept|without assumptions|fictional|imaginary|proposed building)\b").unwrap()).is_match(&norm)
    {return None;}
    let fidelity_scope = clauses
        .iter()
        .copied()
        .filter(|c| !dimension_fallback.is_match(c) && !public_dimension_assumption_clause(c))
        .collect::<Vec<_>>()
        .join("。");
    let remaining=RELAXED.get_or_init(||Regex::new(r"(?i)(?:不要求|不需要|无需)(?:测绘级)?(?:一比一|1\s*:\s*1|精确复原|精确还原|测绘级精度)|\b(?:no need for|not required)\s+(?:a\s+)?(?:survey[- ]grade|1:1|as-built)\b").unwrap()).replace_all(&fidelity_scope," ");
    if STRICT.get_or_init(||Regex::new(r"(?i)测绘级|一比一|1\s*:\s*1|精确(?:复原|还原|重建|尺寸)|严格(?:按|依据|还原|复原)|实测尺寸|真实尺寸|实际尺寸|必须[^，。；,;]{0,20}(?:原貌|现状)|完全一致|(?:没有|找不到|缺少)(?:足够的|可用的)?(?:公开|实景)?(?:照片|图片|图纸)[^，。；,;]{0,12}(?:先别|不要|不建|不得|不能)|(?:必须|须)[^，。；,;]{0,16}(?:照片|图片|图纸)[^，。；,;]{0,8}才|施工级|结构安全|保证合规|\b(?:as[- ]built|survey[- ]grade|exact reconstruction|actual dimensions|structural safety certified|code compliant)\b").unwrap()).is_match(&remaining){return None;}
    // Extract a literal public name independently of the wording of the requested
    // output. Search clause or named concept target may furnish the unique query.
    let mut names = clauses
        .iter()
        .filter_map(|c| named_research_capture(c))
        .collect::<Vec<_>>();
    let target=TARGET.get_or_init(||Regex::new(r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:做|制作|创建|建立|重建|复原|还原|生成|设计)\s*(?:一个|一份|一套|一栋|一座)?(?P<name>[^，。；！？,;]{2,48}?)的[^，。；！？,;]{0,40}(?:概念(?:建筑)?模型|概念草案|(?:可编辑|可调|可调整)(?:的)?(?:(?:原生|精确|建筑|三维|完整|参数化|概念)(?:的)?){0,5}模型)$").unwrap());
    for clause in &clauses {
        let additional = Regex::new(r"^(?:请|请你)?(?:再|还|也|并|同时)(?:帮我)?").unwrap();
        let target_clause = additional.replace(clause, "");
        if explicit_editable_output {
            if let Some(c)=OBJECT.get_or_init(|| Regex::new(
                r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:以|把|将)(?P<name>[^，。；！？,;]{2,48}?)(?:为|作为|当作)(?:建模|研究|参考)?对象$"
            ).unwrap()).captures(&target_clause) {
                let n=c.name("name")?.as_str().trim();
                if !host_literal_subject(n) { return None; }
                names.push(n.to_owned());
            }
        }
        if let Some(c) = target.captures(&target_clause) {
            let n = c.name("name")?.as_str().trim();
            if valid_named_subject(n) || (explicit_editable_output && host_literal_subject(n)) {
                names.push(n.to_owned());
            }
        }
    }
    if names.is_empty() {
        return None;
    }
    if names.iter().any(|n| !host_literal_subject(n)) {
        return None;
    }
    names.sort();
    names.dedup();
    if names.len() == 1 {
        return names.pop();
    }
    // A repeated primary or alias may refer to the single explicitly paired
    // subject. Distinct labels without that pairing remain separate targets.
    let paired = names
        .iter()
        .filter_map(|n| host_alias_parts(n).map(|p| (n, p)))
        .collect::<Vec<_>>();
    if let [(whole, (primary, alias))] = paired.as_slice() {
        if names
            .iter()
            .all(|n| n == *whole || n.as_str() == *primary || n.as_str() == *alias)
        {
            return Some((*whole).clone());
        }
    }
    None
}
/// Public photos/drawings are requested reference material, not local CAD inputs.
/// This route only admits the named search subject; visual evidence is still
/// unbound and this helper cannot grant researched-assumption execution.
pub(crate) fn public_media_reference_subject(prompt: &str) -> Option<String> {
    let clauses: Vec<_> = prompt
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let source_names: Vec<_> = clauses
        .iter()
        .filter_map(|c| named_research_capture(c))
        .collect();
    if (source_names.is_empty() && !clauses.iter().any(|c| natural_research_clause(c)))
        || source_names.len() > 1
        || source_names.iter().any(|n| !valid_named_subject(n))
        || crate::goal_planner::explicitly_offline(prompt)
    {
        return None;
    }
    let target=Regex::new(r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:做|制作|建立|重建|复原|还原|生成)\s*(?:一个|一份|一套|一栋|一座)?(?P<name>[^，。；！？,;]{2,48}?)的(?:可编辑|可调|可调整)(?:的)?(?:建筑)?(?:概念)?(?:建筑)?模型$").unwrap();
    let generic=Regex::new(r"^(?:(?:请你|请帮我|请|帮我|给我)\s*)?(?:做|制作|建立|生成)\s*(?:一个|一份|一套|一栋)?(?:可编辑|可调|可调整)(?:的)?(?:建筑)?(?:概念)?(?:建筑)?模型$").unwrap();
    let assumptions=Regex::new(r"^(?:允许|可以|可接受)(?:使用|采用|有依据的|合理的|明确的)*(?:可调|可调整|可编辑)?概念假设$").unwrap();
    let model_names: Vec<_> = clauses
        .iter()
        .filter_map(|c| {
            target
                .captures(c)
                .map(|m| m.name("name").unwrap().as_str().trim())
        })
        .collect();
    if model_names.len() > 1
        || model_names.iter().any(|n| !valid_named_subject(n))
        || !clauses.iter().any(|c| public_media_reference_clause(c))
        || !clauses
            .iter()
            .any(|c| assumptions.is_match(c) || public_dimension_assumption_clause(c))
    {
        return None;
    }
    let name = match (
        source_names.first().map(String::as_str),
        model_names.first().copied(),
    ) {
        (Some(source), Some(model)) if source == model => source,
        (None, Some(model)) => model,
        (Some(source), None) if clauses.iter().filter(|c| generic.is_match(c)).count() == 1 => {
            source
        }
        _ => return None,
    };
    // Only whole, recognized public-reference clauses are excluded from the
    // private/local-input and precision-conflict tests, never arbitrary text.
    let remaining = clauses
        .iter()
        .copied()
        .filter(|c| {
            !public_media_reference_clause(c)
                && !relaxed_reference_fidelity_clause(c)
                && !public_dimension_assumption_clause(c)
        })
        .collect::<Vec<_>>()
        .join("，");
    if !safe_named_prompt(&remaining, true)
        || prompt.contains(['"', '“', '”', '‘', '’', '「', '」', '『', '』', '`'])
        || Regex::new(r"测绘级|一比一|1:1|精确还原|精确复原|严格还原|严格按|必须[^，。]{0,20}(?:原貌|现状|真实尺寸)|不接受[^，。]{0,20}概念").unwrap().is_match(&remaining)
        || clauses.iter().any(|c| Regex::new(r"^(?:请|请你)?(?:再|还|也|并|同时)(?:帮我)?(?:做|制作|建立|重建|复原|还原|生成)").unwrap().is_match(c))
    {
        return None;
    }
    Some(name.to_owned())
}

/// Natural request for one explicitly named public building. It is only intent, not an execution grant.
pub(crate) fn natural_adjustable_subject(prompt: &str) -> Result<Option<String>> {
    // A public visual-reference wish must retain the evidence-bound route,
    // even when its output wording also matches ordinary concept intake.
    if public_media_reference_subject(prompt).is_some() {
        return Ok(None);
    }
    let norm: String = prompt
        .chars()
        .map(|c| match c as u32 {
            0xff01..=0xff5e => char::from_u32(c as u32 - 0xfee0).unwrap(),
            0x3000 => ' ',
            _ => c,
        })
        .collect();
    let clauses = norm
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
        .map(str::trim)
        .collect::<Vec<_>>();
    if !clauses.iter().any(|c| natural_research_clause(c)) {
        return Ok(None);
    }
    let pattern = r"(?:建立|制作|设计|做|建|生成)\s*(?P<name>[^，。；！？,;]{2,48}?)\s*的(?:可调|可调整|可编辑的?)概念(?:建筑)?模型$";
    let re = Regex::new(&format!(r"^(?:请你|请帮我|请|帮我|给我)?{pattern}"))
        .expect("natural named concept");
    let extra = Regex::new(&format!(r"^(?:再|还|也|并|同时)(?:帮我)?{pattern}"))
        .expect("additional named concept");
    let names = clauses
        .iter()
        .filter_map(|c| {
            re.captures(c)
                .map(|m| m.name("name").unwrap().as_str().trim().to_owned())
        })
        .collect::<Vec<_>>();
    if names.is_empty() {
        return Ok(None);
    }
    if names.len() != 1
        || clauses.iter().any(|c| extra.is_match(c))
        || !safe_named_prompt(&norm, true)
        || norm.contains(['"', '“', '”', '‘', '’', '「', '」', '『', '』', '`'])
    {
        return Err(bad(
            "公开资料请求包含多个目标、私有或矛盾范围，请明确一座公开建筑。",
        ));
    }
    if !public_label(&names[0])
        || !named_chinese_building(&names[0])
        || generic_public_name(&names[0])
        || ["某", "任意", "一个", "一所", "这所", "那所", "另一座"]
            .iter()
            .any(|s| names[0].starts_with(s))
    {
        return Err(bad(PUBLIC_SUBJECT_QUESTION));
    }
    Ok(names.into_iter().next())
}
fn prepare(bytes: &[u8]) -> Result<(Manifest, String, String)> {
    let v = strict_json_bounded(bytes, MAX_DISCOVERY_INPUT)
        .map_err(|_| bad("strict discovery input"))?;
    if !v.is_object() {
        return Err(bad("named discovery request"));
    }
    let r: Input = serde_json::from_value(v).map_err(|_| bad("invalid discovery request"))?;
    if r.schema != "tomoai.reference-public-discovery/1" {
        return Err(bad("discovery schema"));
    }
    let fully_classified = matches!(
        ask(&r.prompt).outcome,
        AskOutcome::GoalIntake { goal, .. }
            if goal.goal_kind == GoalKind::ReferenceReconstruction
                && goal.source == GoalSource::PublicResearch
                && goal.budget_profile != BudgetProfile::LocalOnly
    );
    let media_reference = public_media_reference_subject(&r.prompt);
    let host_candidate = r
        .allow_named_public_fallback
        .then(|| host_public_concept_subject(&r.prompt))
        .flatten();
    let natural = if media_reference.is_none() {
        match natural_adjustable_subject(&r.prompt) {
            Ok(v) => v,
            Err(_) if host_candidate.is_some() => None,
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    let host_concept = (r.allow_named_public_fallback
        && media_reference.is_none()
        && natural.is_none()
        && (!fully_classified || extract_subject(&r.prompt).is_none())
        && named_public_subject_fallback(&r.prompt).is_none())
    .then_some(host_candidate)
    .flatten();
    let (name, basis) = if let Some(name) = host_concept {
        if r.public_subject
            .as_deref()
            .is_some_and(|s| s.trim() != name)
        {
            return Err(bad("public subject must match the original named wish"));
        }
        (name, "host_public_concept_subject_hypothesis")
    } else if let Some(name) = media_reference {
        if !fully_classified
            || r.public_subject
                .as_deref()
                .is_some_and(|s| s.trim() != name)
        {
            return Err(bad("public subject must match original named wish"));
        }
        (name, "local_prompt_subject_hypothesis")
    } else if let Some(name) = natural {
        let compatible = match ask(&r.prompt).outcome {
            AskOutcome::ConceptDraftIntake { .. } | AskOutcome::Unrecognized { .. } => true,
            AskOutcome::GoalClarify {
                candidate: None,
                fields,
                ..
            } => fields.as_slice() == [GoalClarification::GoalKind],
            _ => false,
        };
        if !(fully_classified || (r.allow_named_public_fallback && compatible))
            || r.public_subject
                .as_deref()
                .is_some_and(|s| s.trim() != name)
        {
            return Err(bad("public subject must match original named wish"));
        }
        (name, "operator_enabled_named_public_subject_hypothesis")
    } else if fully_classified {
        match r.public_subject {
            Some(s) if public_label(&s) => (s.trim().to_string(), "host_declared_public_subject"),
            Some(_) => return Err(bad("invalid public subject")),
            None => (
                extract_subject(&r.prompt).ok_or_else(|| bad(PUBLIC_SUBJECT_QUESTION))?,
                "local_prompt_subject_hypothesis",
            ),
        }
    } else {
        let name = r
            .allow_named_public_fallback
            .then(|| named_public_subject_fallback(&r.prompt))
            .flatten()
            .ok_or_else(|| {
                if asks_natural_research(&r.prompt) && safe_named_prompt(&r.prompt, true) {
                    bad(PUBLIC_SUBJECT_QUESTION)
                } else {
                    bad("recognized reference goal requesting public research required")
                }
            })?;
        if r.public_subject
            .as_deref()
            .is_some_and(|s| s.trim() != name)
        {
            return Err(bad("public subject must match the original named wish"));
        }
        (name, "operator_enabled_named_public_subject_hypothesis")
    };
    let language = r.language.unwrap_or_else(|| {
        if name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            Language::Zh
        } else if name.chars().any(|c| "éèàçôùîû".contains(c)) {
            Language::Fr
        } else {
            Language::En
        }
    });
    let manifest = Manifest {
        schema: "tomoai.public-discovery-disclosure/1",
        provider: "wikimedia-encyclopedia-search-leads",
        language,
        public_query: name,
        limit: 5,
        max_response_bytes: MAX_RESPONSE,
        timeout_seconds: 15,
        endpoint: format!(
            "https://{}.wikipedia.org/w/rest.php/v1/search/page",
            language.label()
        ),
    };
    let digest = sha(&serde_json::to_vec(&manifest).map_err(|_| bad("manifest serialization"))?);
    Ok((manifest, digest, basis.into()))
}
pub fn prepare_public_discovery(bytes: &[u8]) -> Result<Value> {
    let (m, d, basis) = prepare(bytes)?;
    Ok(
        json!({"schema":"tomoai.public-discovery-prepared/1","disclosure_manifest":m,"disclosure_sha256":d,"subject_basis":basis,"requires_operator_disclosure_approval":true,"full_prompt_not_in_disclosure":true,"actual_network_calls":0,"actual_model_calls":0,"execution_authorized":false}),
    )
}
fn clean_text(s: &str, n: usize) -> bool {
    !s.is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn percent_segment(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn candidate_rows(response: &[u8], m: &Manifest) -> Result<Vec<Value>> {
    // Remote payload stays data. Only known small metadata fields are projected.
    let v = strict_json_bounded(response, MAX_RESPONSE)
        .map_err(|_| bad("invalid bounded public search response"))?;
    let pages = v["pages"]
        .as_array()
        .ok_or_else(|| bad("missing public search pages"))?;
    if pages.len() > m.limit as usize {
        return Err(bad("unexpected public search count"));
    }
    let mut ids = BTreeSet::new();
    let mut out = Vec::new();
    for p in pages {
        if !p.is_object() {
            return Err(bad("invalid public search row"));
        }
        let id = p["id"]
            .as_u64()
            .filter(|x| *x > 0 && *x <= 9_007_199_254_740_991)
            .ok_or_else(|| bad("invalid page ID"))?;
        let title = p["title"]
            .as_str()
            .filter(|s| clean_text(s, 512))
            .ok_or_else(|| bad("invalid title"))?;
        let key = p["key"]
            .as_str()
            .filter(|s| clean_text(s, 512))
            .ok_or_else(|| bad("invalid page key"))?;
        if !ids.insert(id) {
            return Err(bad("duplicate public page ID"));
        }
        // Descriptions are display-only personal/architecture metadata, not commands.
        let desc = p["description"].as_str().filter(|s| clean_text(s, 1024));
        if key == "." || key == ".." || key.contains("://") {
            return Err(bad("invalid public page key"));
        }
        let page_url = format!(
            "https://{}.wikipedia.org/wiki/{}",
            m.language.label(),
            percent_segment(key)
        );
        out.push(json!({"page_id":id,"title":title,"page_key":key,"page_url":page_url,"description":desc,"language":m.language,"candidate_only":true,"source_identity_verified":false}));
    }
    Ok(out)
}
enum HttpAttempt {
    Success(Vec<u8>, u128),
    Failed(&'static str, u128, Option<u16>, Option<i32>),
}
// Only fixed endpoint and typed internal query builders call this helper.
fn pinned_public_get(
    curl: &Path,
    curl_sha256: &str,
    endpoint: &str,
    params: &[String],
) -> Result<HttpAttempt> {
    if !curl.is_absolute() {
        return Err(bad("absolute pinned curl required"));
    }
    let canonical = fs::canonicalize(curl).map_err(|_| bad("curl unavailable"))?;
    let meta = fs::metadata(&canonical).map_err(|_| bad("curl metadata unavailable"))?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err(bad("curl binary bounds"));
    }
    let bin = fs::read(&canonical).map_err(|_| bad("curl binary unavailable"))?;
    if sha(&bin) != curl_sha256 {
        return Err(bad("curl binary SHA mismatch"));
    }
    drop(bin);
    let start = Instant::now();
    let mut command = Command::new(&canonical);
    crate::public_source_acquisition::configure_research_process(&mut command, true, |name| {
        std::env::var_os(name)
    });
    command.args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--max-time",
        "15",
        "--connect-timeout",
        "8",
        "--proto",
        "=https",
        "--globoff",
        "--max-redirs",
        "0",
        "--max-filesize",
        "262144",
        "--user-agent",
        "TOMOAI-Research/0.1 (https://github.com/mikidaren/TOMOAI)",
        "--get",
    ]);
    for param in params {
        command.args(["--data-urlencode", param.as_str()]);
    }
    let mut child = command
        .args(["--write-out", "\nTOMOAI_HTTP:%{http_code}"])
        .arg(endpoint)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            Fault::new(
                ErrorCode::Unsupported,
                "public discovery transport could not start",
            )
        })?;
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or_else(|| bad("missing transport stdout"))?
        .take((MAX_RESPONSE + 64) as u64)
        .read_to_end(&mut output);
    if read.is_err() || output.len() > MAX_RESPONSE + 32 {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(HttpAttempt::Failed(
            "response_budget_or_read_failure",
            start.elapsed().as_millis(),
            None,
            None,
        ));
    }
    let status = child.wait().map_err(|_| bad("transport wait failed"))?;
    let marker = b"\nTOMOAI_HTTP:200";
    let elapsed = start.elapsed().as_millis();
    if !status.success() || !output.ends_with(marker) {
        let observed = output
            .get(output.len().saturating_sub(3)..)
            .filter(|_| {
                output.len() >= marker.len()
                    && &output[output.len() - marker.len()..output.len() - 3] == b"\nTOMOAI_HTTP:"
            })
            .and_then(|v| std::str::from_utf8(v).ok())
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|n| (100..=599).contains(n));
        return Ok(HttpAttempt::Failed(
            "failed_or_unknown_no_replay",
            elapsed,
            observed,
            status.code(),
        ));
    }
    output.truncate(output.len() - marker.len());
    Ok(HttpAttempt::Success(output, elapsed))
}

/// Operator-only test carrier. Owner supplies and pins trusted curl; not MCP.
pub fn run_public_discovery(
    bytes: &[u8],
    curl: &Path,
    curl_sha256: &str,
    approved_sha256: &str,
) -> Result<Value> {
    let (m, d, basis) = prepare(bytes)?;
    if d != approved_sha256 {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact public disclosure manifest not approved",
        ));
    }
    let (body, elapsed) = match pinned_public_get(
        curl,
        curl_sha256,
        &m.endpoint,
        &[format!("q={}", m.public_query), "limit=5".into()],
    )? {
        HttpAttempt::Success(body, elapsed) => (body, elapsed),
        HttpAttempt::Failed(state, elapsed, _, _) => {
            return Ok(
                json!({"schema":"tomoai.public-discovery-report/1","state":state,"disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":0,"elapsed_ms":elapsed,"retry_allowed":false,"execution_authorized":false}),
            );
        }
    };
    let candidates = match candidate_rows(&body, &m) {
        Ok(v) => v,
        Err(_) => {
            return Ok(
                json!({"schema":"tomoai.public-discovery-report/1","state":"invalid_response_no_replay","disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":1,"http_status":200,"response_bytes":body.len(),"response_sha256":sha(&body),"elapsed_ms":elapsed,"retry_allowed":false,"execution_authorized":false}),
            );
        }
    };
    Ok(
        json!({"schema":"tomoai.public-discovery-report/1","state":if candidates.is_empty(){"no_candidates"}else{"search_leads"},"disclosure_manifest":m,"disclosure_sha256":d,"subject_basis":basis,"transport_attempts":1,"verified_http_successes":1,"http_status":200,"response_bytes":body.len(),"response_sha256":sha(&body),"elapsed_ms":elapsed,"curl_sha256":curl_sha256,"candidates":candidates,"actual_model_calls":0,"primary_source_retrieval_performed":false,"retry_allowed":false,"execution_authorized":false}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkRequest {
    schema: String,
    search_report_json: String,
    selected_page_id: u64,
}
#[derive(Serialize)]
struct LinkManifest {
    schema: &'static str,
    language: Language,
    page_id: u64,
    expected_title: String,
    search_response_sha256: String,
    endpoint: String,
    limit: u8,
    timeout_seconds: u8,
    max_response_bytes: usize,
}
fn link_manifest(bytes: &[u8]) -> Result<(LinkManifest, String)> {
    let v = strict_json_bounded(bytes, MAX_DISCOVERY_INPUT)
        .map_err(|_| bad("strict source link request"))?;
    if !v.is_object() {
        return Err(bad("named source link request"));
    }
    let r: LinkRequest =
        serde_json::from_value(v).map_err(|_| bad("invalid source link request"))?;
    if r.schema != "tomoai.public-source-link-request/1"
        || r.selected_page_id == 0
        || r.selected_page_id > 9_007_199_254_740_991
    {
        return Err(bad("invalid selected page"));
    }
    let report = strict_json_bounded(r.search_report_json.as_bytes(), MAX_DISCOVERY_INPUT)
        .map_err(|_| bad("invalid prior search receipt"))?;
    if report["schema"] != "tomoai.public-discovery-report/1"
        || report["state"] != "search_leads"
        || report["verified_http_successes"] != 1
        || report["http_status"] != 200
    {
        return Err(bad("prior search lead receipt needed"));
    }
    let hash = report["response_sha256"]
        .as_str()
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or_else(|| bad("search response digest"))?;
    let language: Language =
        serde_json::from_value(report["disclosure_manifest"]["language"].clone())
            .map_err(|_| bad("source link language"))?;
    let candidates = report["candidates"]
        .as_array()
        .filter(|a| a.len() <= 5)
        .ok_or_else(|| bad("search candidates missing"))?;
    let selected = candidates
        .iter()
        .filter(|a| a["page_id"].as_u64() == Some(r.selected_page_id))
        .collect::<Vec<_>>();
    if selected.len() != 1 || selected[0]["language"] != report["disclosure_manifest"]["language"] {
        return Err(bad("page not uniquely selected from prior receipt"));
    }
    let title = selected[0]["title"]
        .as_str()
        .filter(|s| clean_text(s, 512))
        .ok_or_else(|| bad("selected title"))?;
    let m = LinkManifest {
        schema: "tomoai.public-source-link-disclosure/1",
        language,
        page_id: r.selected_page_id,
        expected_title: title.into(),
        search_response_sha256: hash.into(),
        endpoint: format!("https://{}.wikipedia.org/w/api.php", language.label()),
        limit: 50,
        timeout_seconds: 15,
        max_response_bytes: MAX_RESPONSE,
    };
    let d = sha(&serde_json::to_vec(&m).map_err(|_| bad("link manifest encoding"))?);
    Ok((m, d))
}
pub fn prepare_public_source_links(bytes: &[u8]) -> Result<Value> {
    let (m, d) = link_manifest(bytes)?;
    Ok(
        json!({"schema":"tomoai.public-source-link-prepared/1","disclosure_manifest":m,"disclosure_sha256":d,"requires_operator_disclosure_approval":true,"prior_receipt_not_authenticated":true,"execution_authorized":false,"actual_network_calls":0}),
    )
}
fn link_rows(bytes: &[u8], m: &LinkManifest) -> Result<(Vec<Value>, usize, bool)> {
    let v = strict_json_bounded(bytes, MAX_RESPONSE).map_err(|_| bad("invalid link response"))?;
    let pages = v["query"]["pages"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or_else(|| bad("page response shape"))?;
    let p = &pages[0];
    if p["pageid"].as_u64() != Some(m.page_id) || p["title"].as_str() != Some(&m.expected_title) {
        return Err(bad("source page identity differs from selected candidate"));
    }
    let empty = Vec::new();
    let urls = match p.get("extlinks") {
        None => &empty,
        Some(v) => v
            .as_array()
            .filter(|a| a.len() <= 50)
            .ok_or_else(|| bad("link result cap"))?,
    };
    let mut out = Vec::new();
    let mut rejected = 0;
    let mut seen = BTreeSet::new();
    for x in urls {
        let Some(url) = x["url"]
            .as_str()
            .filter(|v| clean_text(v, 2048) && v.starts_with("https://"))
        else {
            rejected += 1;
            continue;
        };
        if url.contains(['\\', '\n', '\r', '<', '>', ' ']) {
            rejected += 1;
            continue;
        }
        let host = url
            .strip_prefix("https://")
            .unwrap()
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        if host.is_empty()
            || host.contains(['@', ':', '%'])
            || !host.contains('.')
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        {
            rejected += 1;
            continue;
        }
        if seen.insert(url) {
            out.push(json!({"url":url,"host":host,"candidate_only":true,"registry_domain_hint":host.ends_with(".gouv.fr")||host.ends_with(".gov")||host=="unesco.org"||host.ends_with(".unesco.org"),"not_fetched":true}));
        }
    }
    Ok((out, rejected, v.get("continue").is_some()))
}
pub fn run_public_source_links(
    bytes: &[u8],
    curl: &Path,
    curl_sha256: &str,
    approved_sha256: &str,
) -> Result<Value> {
    let (m, d) = link_manifest(bytes)?;
    if d != approved_sha256 {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact public source link disclosure not approved",
        ));
    }
    let params = [
        "action=query".into(),
        "prop=extlinks".into(),
        format!("pageids={}", m.page_id),
        "ellimit=50".into(),
        "format=json".into(),
        "formatversion=2".into(),
    ];
    let (body, elapsed) = match pinned_public_get(curl, curl_sha256, &m.endpoint, &params)? {
        HttpAttempt::Success(b, e) => (b, e),
        HttpAttempt::Failed(state, e, _, _) => {
            return Ok(
                json!({"schema":"tomoai.public-source-link-report/1","state":state,"disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":0,"elapsed_ms":e,"retry_allowed":false,"execution_authorized":false}),
            );
        }
    };
    let (links, rejected, more) = match link_rows(&body, &m) {
        Ok(v) => v,
        Err(_) => {
            return Ok(
                json!({"schema":"tomoai.public-source-link-report/1","state":"invalid_response_no_replay","disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":1,"http_status":200,"response_bytes":body.len(),"response_sha256":sha(&body),"elapsed_ms":elapsed,"retry_allowed":false,"execution_authorized":false}),
            );
        }
    };
    Ok(
        json!({"schema":"tomoai.public-source-link-report/1","state":if links.is_empty(){"no_https_leads"}else{"source_leads"},"manifest":m,"disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":1,"http_status":200,"response_bytes":body.len(),"response_sha256":sha(&body),"elapsed_ms":elapsed,"links":links,"excluded_non_https_or_invalid":rejected,"has_more":more,"primary_source_retrieval_performed":false,"execution_authorized":false,"retry_allowed":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn req(prompt: &str) -> Vec<u8> {
        json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt})
            .to_string()
            .into_bytes()
    }
    fn prompt() -> Vec<u8> {
        req("请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。")
    }
    #[test]
    fn minimal_disclosure_not_whole_prompt_and_unbound_private_refusal() {
        let p = prepare_public_discovery(&prompt()).unwrap();
        assert_eq!(p["disclosure_manifest"]["public_query"], "示例图书馆");
        assert_eq!(
            p["disclosure_manifest"]["endpoint"],
            "https://zh.wikipedia.org/w/rest.php/v1/search/page"
        );
        assert!(!p["disclosure_manifest"].to_string().contains("架空柱"));
        assert_eq!(p["actual_network_calls"], 0);
        for text in [
            "用公开资料把这栋建筑建成模型",
            "用公开资料把我的项目A建成模型",
            "上网搜寻资料把内部项目建成模型",
            "用参考照片把这栋建筑做成模型",
            "请按CAD图纸重建建筑",
            "上网搜寻资料把马赛公寓和朗香教堂建成模型",
            "请根据公开资料把马赛公寓建成模型，不要联网",
        ] {
            assert!(prepare_public_discovery(&req(text)).is_err(), "{text}");
        }
    }
    const ORIGINAL_WISH: &str = "请帮我把乌得勒支的里特维尔德·施罗德住宅做成一个尽可能还原实物、之后还能继续修改的三维建筑模型。";
    fn opt_in_req(prompt: &str) -> Value {
        json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,
            "allow_named_public_fallback":true})
    }
    #[test]
    fn explicitly_enabled_named_wish_keeps_unchanged_prompt_and_minimal_disclosure() {
        assert!(prepare_public_discovery(&req(ORIGINAL_WISH)).is_err());
        let raw = opt_in_req(ORIGINAL_WISH).to_string();
        let prepared = prepare_public_discovery(raw.as_bytes()).unwrap();
        assert_eq!(
            prepared["subject_basis"],
            "operator_enabled_named_public_subject_hypothesis"
        );
        assert_eq!(
            prepared["disclosure_manifest"]["public_query"],
            "乌得勒支的里特维尔德·施罗德住宅"
        );
        assert!(!prepared["disclosure_manifest"]
            .to_string()
            .contains("还原实物"));
        assert_eq!(prepared["requires_operator_disclosure_approval"], true);
        assert_eq!(prepared["execution_authorized"], false);
        assert_eq!(prepared["actual_network_calls"], 0);
        assert_eq!(
            prepare_commons_images(raw.as_bytes()).unwrap()["disclosure_manifest"]["public_query"],
            prepared["disclosure_manifest"]["public_query"]
        );
        let refused =
            run_public_discovery(raw.as_bytes(), Path::new("not-a-curl"), "invalid", "wrong")
                .unwrap_err();
        assert_eq!(refused.code, ErrorCode::WriteNotAuthorized);
        assert!(prepare_public_discovery(
            opt_in_req("请帮我把悉尼歌剧院做成之后可以修改的建筑模型。")
                .to_string()
                .as_bytes()
        )
        .is_ok());
    }
    #[test]
    fn named_wish_scope_does_not_accept_private_inputs_overrides_or_other_clarifications() {
        let mut override_subject = opt_in_req(ORIGINAL_WISH);
        override_subject["public_subject"] = json!("悉尼歌剧院");
        assert!(prepare_public_discovery(override_subject.to_string().as_bytes()).is_err());
        for prompt in [
            "请把这栋建筑做成可编辑的建筑模型。",
            "请帮我把我朋友的李家住宅做成可编辑的建筑模型。",
            "请帮我把客户的示例博物馆做成可编辑的建筑模型。",
            "请把东京国立博物馆做成可编辑的建筑模型，并使用附件。",
            "请把东京国立博物馆做成可编辑的建筑模型，按这个CAD。",
            "请把东京国立博物馆做成可编辑的建筑模型，按CAD图。",
            "请把东京国立博物馆和悉尼歌剧院做成可编辑的建筑模型。",
            "请把东京国立博物馆做成可编辑的建筑模型，参考我上传的私图。",
            "请把东京国立博物馆做成可编辑的建筑模型，禁止联网。",
            "请把东京国立博物馆做成可编辑的建筑模型，不可搜索。",
            "请把东京国立博物馆做成可编辑的建筑模型，参考 ｈｔｔｐｓ：／／example.org。",
            "请把东京国立博物馆做成可编辑的建筑模型，参考 foo.pdf。",
            "不用问我，照这张图直接建完整三维。",
            "告诉我这栋楼怎么走。",
        ] {
            assert!(
                prepare_public_discovery(opt_in_req(prompt).to_string().as_bytes()).is_err(),
                "{prompt}"
            );
        }
    }
    #[test]
    fn search_parser_uses_metadata_not_html_and_rejects_duplicate() {
        let (m, _, _) = prepare(&prompt()).unwrap();
        let row = json!({"id":77,"key":"Example_Library","title":"Example Library","description":"Public candidate","excerpt":"<script>untrusted</script>","thumbnail":{"url":"https://example.invalid/private"}});
        let result =
            candidate_rows(json!({"pages":[row.clone()]}).to_string().as_bytes(), &m).unwrap();
        assert_eq!(
            result[0]["page_url"],
            "https://zh.wikipedia.org/wiki/Example_Library"
        );
        assert!(result[0].get("excerpt").is_none());
        assert!(result[0].get("thumbnail").is_none());
        assert_eq!(result[0]["description"], "Public candidate");
        assert_eq!(result[0]["source_identity_verified"], false);
        assert!(candidate_rows(
            json!({"pages":[row.clone(),row]}).to_string().as_bytes(),
            &m
        )
        .is_err());
    }
    fn search_report() -> Value {
        json!({"schema":"tomoai.public-discovery-report/1","state":"search_leads","verified_http_successes":1,"http_status":200,"response_sha256":"a".repeat(64),"disclosure_manifest":{"language":"zh"},"candidates":[{"page_id":77,"title":"Public fixture","language":"zh"}]})
    }
    fn link_req() -> Vec<u8> {
        json!({"schema":"tomoai.public-source-link-request/1","search_report_json":search_report().to_string(),"selected_page_id":77}).to_string().into_bytes()
    }
    #[test]
    fn selected_source_link_is_bound_and_not_auto_fetched() {
        let (m, _) = link_manifest(&link_req()).unwrap();
        let rsp = json!({"query":{"pages":[{"pageid":77,"title":"Public fixture","extlinks":[{"url":"https://example.gov/register"},{"url":"http://example.org"},{"url":"https://a@evil.example/path"},{"url":"https://example.gov/register"}]}]}});
        let (r, n, more) = link_rows(rsp.to_string().as_bytes(), &m).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(n, 2);
        assert!(!more);
        assert_eq!(r[0]["not_fetched"], true);
        let mut bad = rsp;
        bad["query"]["pages"][0]["pageid"] = json!(78);
        assert!(link_rows(bad.to_string().as_bytes(), &m).is_err());
    }
    #[test]
    fn wrong_approval_or_missing_selection_denies_before_transport() {
        let fake = Path::new("not-a-curl");
        let e = run_public_discovery(&prompt(), fake, "invalid", "wrong").unwrap_err();
        assert_eq!(e.code, ErrorCode::WriteNotAuthorized);
        let e = run_public_source_links(&link_req(), fake, "invalid", "wrong").unwrap_err();
        assert_eq!(e.code, ErrorCode::WriteNotAuthorized);
        let bad = json!({"schema":"tomoai.public-source-link-request/1","search_report_json":search_report().to_string(),"selected_page_id":78});
        assert!(prepare_public_source_links(bad.to_string().as_bytes()).is_err());
    }
}

fn commons_prepare_bound(
    bytes: &[u8],
    alias: Option<(u64, &str, crate::reference_identity::WikiLanguage)>,
) -> Result<(Value, String)> {
    let (bound, _, _) = prepare(bytes)?;
    let mut m = json!({"schema":"tomoai.commons-image-disclosure/1","endpoint":"https://commons.wikimedia.org/w/api.php","query_kind":"file_title_prefix","requested_thumbnail_px":[1280,1280],"public_query":bound.public_query,"namespace":6,"limit":5,"timeout_seconds":15,"max_response_bytes":MAX_RESPONSE});
    if let Some((id, title, lang)) = alias {
        if id == 0 || !public_label(title) || title == bound.public_query {
            return Err(bad("distinct actual returned Commons alias required"));
        }
        m["query_kind"] = json!("file_full_text_alias");
        m["public_query"] = json!(title);
        m["original_public_subject"] = json!(bound.public_query);
        m["original_request_sha256"] = json!(sha(bytes));
        m["candidate_selection"] = json!({"page_id":id,"page_link_language":lang,"title":title,"subject_match_verified":false});
    }
    let d = sha(&serde_json::to_vec(&m).map_err(|_| bad("Commons manifest"))?);
    Ok((m, d))
}
pub fn prepare_commons_images(bytes: &[u8]) -> Result<Value> {
    prepare_commons_images_bound(bytes, None)
}
pub(crate) fn prepare_commons_images_bound(
    bytes: &[u8],
    alias: Option<(u64, &str, crate::reference_identity::WikiLanguage)>,
) -> Result<Value> {
    let (m, d) = commons_prepare_bound(bytes, alias)?;
    Ok(
        json!({"schema":"tomoai.commons-image-prepared/1","disclosure_manifest":m,"disclosure_sha256":d,"requires_operator_disclosure_approval":true,"actual_network_calls":0}),
    )
}
pub fn run_commons_images(
    bytes: &[u8],
    curl: &Path,
    curl_sha: &str,
    approved: &str,
) -> Result<Value> {
    run_commons_images_bound(bytes, curl, curl_sha, approved, None).map(|(report, _)| report)
}
pub(crate) fn run_commons_images_bound(
    bytes: &[u8],
    curl: &Path,
    curl_sha: &str,
    approved: &str,
    alias: Option<(u64, &str, crate::reference_identity::WikiLanguage)>,
) -> Result<(Value, Option<Vec<u8>>)> {
    let (m, d) = commons_prepare_bound(bytes, alias)?;
    if approved != d {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "exact Commons disclosure not approved",
        ));
    }
    let query = m["public_query"]
        .as_str()
        .ok_or_else(|| bad("bound query absent"))?;
    let mut args=["action=query".into(),"format=json".into(),"formatversion=2".into(),"generator=prefixsearch".into(),"gpsnamespace=6".into(),"gpslimit=5".into(),format!("gpssearch={}",m["public_query"].as_str().ok_or_else(||bad("bound query absent"))?),"prop=imageinfo".into(),"iiprop=url|size|mime|timestamp|sha1|extmetadata|thumbmime".into(),"iiurlwidth=1280".into(),"iiurlheight=1280".into(),"iiextmetadatafilter=LicenseShortName|LicenseUrl|Artist|Credit|Restrictions|AttributionRequired|License".into()];
    // Distinct real alias query uses Commons' ordinary full-text file search;
    // the original-subject search remains title-prefix; both request bounded renditions.
    if alias.is_some() {
        args[3] = "generator=search".into();
        args[4] = "gsrnamespace=6".into();
        args[5] = "gsrlimit=5".into();
        args[6] = format!("gsrsearch={query}");
    }
    match pinned_public_get(
        curl,
        curl_sha,
        "https://commons.wikimedia.org/w/api.php",
        &args,
    )? {
        HttpAttempt::Failed(state, ms, http, code) => Ok((
            json!({"schema":"tomoai.commons-image-search/1","state":state,"disclosure_sha256":d,"transport_attempts":1,"verified_http_successes":0,"elapsed_ms":ms,"transport_exit_code":code,"http_status":http,"retry_allowed":false}),
            None,
        )),
        HttpAttempt::Success(body, ms) => Ok((commons_metadata_report(&body, &d, ms), Some(body))),
    }
}

fn commons_metadata_report(body: &[u8], d: &str, ms: u128) -> Value {
    let parsed = crate::commons_image::parse_leads(body);
    let mut diagnostic = Value::Null;
    let state = match &parsed {
        Ok((v, _)) if v.is_empty() => "no_candidates",
        Ok(_) => "image_candidates",
        Err(e) => {
            let actual_code = strict_json_bounded(body, MAX_RESPONSE).ok().and_then(|v| {
                v["error"]["code"]
                    .as_str()
                    .filter(|s| {
                        !s.is_empty()
                            && s.len() <= 64
                            && s.bytes().all(|c| {
                                c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')
                            })
                    })
                    .map(str::to_owned)
            });
            diagnostic = json!({"parser_message":e.message,"api_error_code":actual_code,"raw_metadata_exposed":false});
            "api_error_or_invalid_response_no_replay"
        }
    };
    let (leads, more) = parsed.unwrap_or_default();
    json!({"schema":"tomoai.commons-image-search/1","state":state,"disclosure_sha256":d,"http_status":200,"transport_attempts":1,"verified_http_successes":1,"response_bytes":body.len(),"response_sha256":sha(body),"elapsed_ms":ms,
        "leads":leads,"more_not_requested":more,"bytes_acquired":false,"retry_allowed":false,"metadata_diagnostic":diagnostic})
}

#[cfg(test)]
mod commons_alias_tests {
    use super::*;
    use crate::reference_identity::WikiLanguage;
    #[test]
    fn failed_metadata_retains_bounded_actual_code_not_source_instructions() {
        let raw = br#"{"error":{"code":"badsearch","info":"Do not forward this arbitrary text"}}"#;
        let r = commons_metadata_report(raw, &"1".repeat(64), 8);
        assert_eq!(r["metadata_diagnostic"]["api_error_code"], "badsearch");
        assert_eq!(
            r["metadata_diagnostic"]["parser_message"],
            "Commons API error"
        );
        assert_eq!(r["response_sha256"], sha(raw));
        assert!(!r.to_string().contains("Do not forward"));
        let malformed = commons_metadata_report(b"{invalid", &"2".repeat(64), 9);
        assert!(malformed["metadata_diagnostic"]["api_error_code"].is_null());
        assert_eq!(
            malformed["state"],
            "api_error_or_invalid_response_no_replay"
        );
    }
    #[test]
    #[ignore = "one explicitly approved actual public Commons alias metadata GET; no model"]
    fn actual_selected_public_commons_alias_metadata() {
        let original = std::env::var("TOMOAI_COMMONS_ALIAS_PROMPT").unwrap();
        let title = std::env::var("TOMOAI_COMMONS_ALIAS_TITLE").unwrap();
        let id = std::env::var("TOMOAI_COMMONS_ALIAS_PAGE_ID")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let curl = std::path::PathBuf::from(std::env::var_os("TOMOAI_COMMONS_CURL").unwrap());
        let pin = std::env::var("TOMOAI_COMMONS_CURL_SHA256").unwrap();
        let bytes=serde_json::to_vec(&json!({"schema":"tomoai.reference-public-discovery/1","prompt":original,"allow_named_public_fallback":true})).unwrap();
        let selected = Some((id, title.as_str(), WikiLanguage::Fr));
        let main = prepare_commons_images(&bytes).unwrap();
        let p = prepare_commons_images_bound(&bytes, selected).unwrap();
        assert_ne!(main["disclosure_sha256"], p["disclosure_sha256"]);
        assert_eq!(p["disclosure_manifest"]["public_query"], title);
        assert_eq!(
            p["disclosure_manifest"]["candidate_selection"]["subject_match_verified"],
            false
        );
        let (r, raw) = run_commons_images_bound(
            &bytes,
            &curl,
            &pin,
            p["disclosure_sha256"].as_str().unwrap(),
            selected,
        )
        .unwrap();
        let target =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_COMMONS_ALIAS_RECEIPT").unwrap());
        use std::io::Write;
        if let Some(raw) = raw {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target.with_extension("raw.json"))
                .unwrap();
            f.write_all(&raw).unwrap();
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .unwrap();
        f.write_all(&serde_json::to_vec(&r).unwrap()).unwrap();
        println!(
            "actual Commons alias state={} http={} returned={} eligible={} elapsed_ms={}",
            r["state"],
            r["http_status"],
            r["leads"].as_array().map(Vec::len).unwrap_or(0),
            r["leads"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v["acquisition_eligible"] == true)
                .count(),
            r["elapsed_ms"]
        );
        assert_eq!(r["transport_attempts"], 1);
        assert_eq!(r["retry_allowed"], false);
    }
}

#[cfg(test)]
mod named_concept_route_tests {
    use super::*;
    #[test]
    fn explicit_public_named_concept_only_and_private_fiction_guards() {
        let rest = "做成可编辑建筑模型。请做一个可编辑的概念模型。允许使用可调概念假设。";
        let input = format!("把蓝河市立图书馆{rest}");
        assert_eq!(
            named_public_subject_fallback(&input),
            Some("蓝河市立图书馆".into())
        );
        for name in [
            "虚构蓝河市立图书馆",
            "拟建蓝河市立图书馆",
            "未公开的蓝河图书馆",
            "客户的蓝河图书馆",
            "我家的蓝河图书馆",
        ] {
            assert!(
                named_public_subject_fallback(&format!("把{name}{rest}")).is_none(),
                "{name}"
            );
        }
        for suffix in [
            "不要上网",
            "以实体照片为准",
            "尺寸必须以现场丈量数据为准",
            "不允许任何假设",
        ] {
            assert!(
                named_public_subject_fallback(&format!("{input}{suffix}")).is_none(),
                "{suffix}"
            );
        }
    }
}

#[cfg(test)]
mod natural_scope_tests {
    use super::*;
    #[test]
    fn flexible_public_concept_search_separates_named_subject_from_freeform_output() {
        let prompt="请帮我搜集柯布西耶设计的马赛公寓的公开可信建筑照片和资料，做一个完整可编辑的建筑概念模型。请以真实建筑照片为主要参考，优先寻找能够看清整体比例和完整立面的照片，并尽量对照不同视角（例如整体正立面和侧立面、局部细节）来理解构件节奏，不要只凭屋顶或局部特写推测整栋比例。能取得平立剖资料也可用作参考。缺少尺寸时可作明确合理可调整的概念假设，不要求测绘级一比一。请自主资料检索、观察、建模，尽可能还原实体建筑外观，包括楼层、立面凹凸和重复构件、栏杆、色彩、屋顶及底层架空；使用Block和Group组织原生精确几何，输出实际可编辑模型和四视图。";
        let other="搜集海湾音乐厅的公开建筑资料和照片，制作一份完整可编辑建筑概念模型。参考正侧两面及可取得的平立剖，尺度由你决定；不要求精确复原。";
        let target="搜索公开建筑照片和资料，制作一座海湾音乐厅的完整可编辑建筑概念模型。对照外观与屋顶、开放空间，合理假设缺失的尺寸，无需测绘级精度。";
        for (p, name) in [
            (prompt, "柯布西耶设计的马赛公寓"),
            (other, "海湾音乐厅"),
            (target, "海湾音乐厅"),
        ] {
            assert_eq!(host_public_concept_subject(p).as_deref(), Some(name), "{p}");
            let raw=serde_json::to_vec(&json!({"schema":"tomoai.reference-public-discovery/1","prompt":p,"allow_named_public_fallback":true})).unwrap();
            let plan = prepare_public_discovery(&raw).unwrap();
            assert_eq!(plan["disclosure_manifest"]["public_query"], name);
        }
        for tail in [
            "必须测绘级一比一。",
            "请上传私有项目图纸。",
            "禁止联网。",
            "不允许假设。",
            "修改当前工程。",
        ] {
            assert!(
                host_public_concept_subject(&format!("{prompt}{tail}")).is_none(),
                "{tail}"
            );
        }
        assert!(host_public_concept_subject(&prompt.replace("公开可信", "私人")).is_none());
    }
    #[test]
    fn architecture_word_pairs_are_not_private_file_or_url_paths() {
        // Reuse an established public named concept phrasing; no special case
        // for any actual building, and no external request in this test.
        let base="搜集海湾音乐厅的公开建筑资料和照片，制作一份完整可编辑建筑概念模型。参考正侧两面及可取得的平立剖，尺度由你决定；不要求精确复原。";
        for phrase in [
            "window/panel proportions",
            "wall / slab thickness",
            "façade/glazing materials",
            "door/window openings",
        ] {
            let input = format!("{base} Prioritize {phrase}.");
            let plan=prepare_public_discovery(&serde_json::to_vec(&json!({"schema":"tomoai.reference-public-discovery/1","prompt":input,"allow_named_public_fallback":true})).unwrap()).unwrap();
            assert_eq!(plan["disclosure_manifest"]["public_query"], "海湾音乐厅");
            assert!(!has_path_like_slash(phrase));
        }
        for loc in [
            "C:/window/panel proportions",
            "https://window/panel proportions",
            "window/panel.dxf",
            "window/panel proportions.txt",
            "file window/panel proportions",
            "/window/panel proportions",
            "folder/window/panel proportions",
            "window/panel proportions/other",
            "window/panel",
            "window / panel / floor dimensions",
        ] {
            assert!(has_path_like_slash(loc), "{loc}");
            let input = format!("{base} {loc}");
            assert!(host_public_concept_subject(&input).is_none(), "{loc}");
        }
    }

    #[test]
    fn explicit_photo_fallback_only_admits_affirmative_source_bounded_clauses() {
        assert_eq!(
            public_named_research_clause("请上网收集法国马赛公寓的可信公开照片和资料").as_deref(),
            Some("法国马赛公寓")
        );
        assert!(public_media_reference_clause(
            "以真实实体公开照片和可用图纸为参考"
        ));
        for clause in [
            "照片不足也可以先按实际取得的公开资料完成可调草案",
            "如果没有足够的公开照片仍可以依据已获得的公开资料生成可编辑概念模型",
        ] {
            assert!(photo_fallback_reference_clause(clause), "{clause}");
        }
        for clause in [
            "照片不足也不能先按实际取得的公开资料完成可调草案",
            "照片不足先别建模",
            "没有照片也可以直接猜测建筑模型",
            "不允许照片不足时用其他资料",
        ] {
            assert!(!photo_fallback_reference_clause(clause), "{clause}");
        }
    }
    #[test]
    fn natural_public_name_is_unique_and_conflicting_or_private_requests_refused() {
        let first = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        assert_eq!(
            natural_adjustable_subject(first).unwrap().as_deref(),
            Some("蓝河市立图书馆")
        );
        assert_eq!(
            natural_adjustable_subject(&format!("{first}不需要现场丈量。"))
                .unwrap()
                .as_deref(),
            Some("蓝河市立图书馆")
        );
        for q in ["上网找资料，帮我做某个公共建筑的可调概念模型。","上网找资料，帮我做客户尚未公开的蓝河图书馆的可调概念模型。","上网找资料，帮我做蓝河市立图书馆的可调概念模型。尺寸必须以现场丈量数据为准，不允许任何假设。","上网找资料，帮我做蓝河市立图书馆的可调概念模型。再做红湖博物馆的可调概念模型。","上网找资料，帮我做蓝河市立图书馆的可调概念模型。禁止联网。"] {assert!(natural_adjustable_subject(q).is_err(),"{q}");}
        assert!(natural_adjustable_subject(
            "有人建议上网找资料，帮我做蓝河市立图书馆的可调概念模型。"
        )
        .unwrap()
        .is_none());
        assert!(natural_adjustable_subject("帮我做一个可编辑的概念模型。")
            .unwrap()
            .is_none());
    }
}

#[path = "openverse_image.rs"]
pub(crate) mod openverse_image;
pub use openverse_image::{
    acquire_retained_openverse_image, prepare_openverse_images, run_openverse_images,
    run_openverse_images_retained,
};
