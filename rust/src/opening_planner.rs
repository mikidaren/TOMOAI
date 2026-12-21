//! Bounded W1/W2 syntax. A proposal requests a semantic wall-opening edit,
//! not a Move on the wall or a cut. It carries no host identity, geometry,
//! evidence of feasibility, authorization, or commitment.
use crate::{
    opening_contract::{validate_move_opening, MoveOpeningIntent},
    planner::{normalize, normalize_width, to_mm},
    types::ErrorCode,
};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MAX_INPUT: usize = 2048;
const NUMBER: &str = r"[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)";
const LENGTH_UNIT: &str = r"(?:毫米|公厘|米|millimet(?:er|re)s?|met(?:er|re)s?|mm|m)";
macro_rules! re {
    ($p:expr) => {{
        static RX: OnceLock<Regex> = OnceLock::new();
        RX.get_or_init(|| Regex::new($p).expect("static opening planner grammar"))
    }};
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OpeningPlan {
    Proposal {
        intent: MoveOpeningIntent,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Clarify {
        fields: Vec<String>,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Unrecognized {
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Refuse {
        code: ErrorCode,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
}
fn refuse(code: ErrorCode, message: impl Into<String>) -> OpeningPlan {
    OpeningPlan::Refuse {
        code,
        message: message.into(),
        model_calls: 0,
    }
}
fn invalid(message: &str) -> OpeningPlan {
    refuse(ErrorCode::InvalidIntent, message)
}
fn unsupported() -> OpeningPlan {
    refuse(ErrorCode::Unsupported,
        "窗洞试点仅表达单个选中墙所属唯一矩形贯穿窗洞的世界X相对平移；保持外墙边界、洞口尺寸、窗台高度和其他对象，不能改变这些条件、替换墙、复合编辑或绕过确认。")
}
fn unknown() -> OpeningPlan {
    OpeningPlan::Unrecognized {
        message: "未识别为单个选中墙所属窗洞的相对平移。".into(),
        model_calls: 0,
    }
}

// Preservation is an invariant of the operation even without a suffix. We
// accept a bounded grammar of explicit reaffirmations, never drop individual
// words such as “wall”, “size”, “keep”, “unchanged” from arbitrary instructions.
// A contradictory or unrecognized clause never loosens the invariant.
const CN_KEEP_TERM: &str = r"(?:墙外边界|墙体外边界|墙体外轮廓|墙外轮廓|洞口尺寸|窗洞尺寸|原尺寸|窗台高度|窗台标高|单个四边封闭的窗洞|单个闭合矩形窗洞|单个贯穿矩形窗洞|其他对象|其他墙体)";
const EN_KEEP_TERM: &str = r"(?:(?:outer\s+)?wall\s+(?:boundary|envelope)|wall(?:'s)?\s+outer\s+(?:boundary|envelope)|(?:window\s+)?opening\s+(?:size|dimensions)|original\s+(?:size|dimensions)|sill\s+height|single\s+(?:closed\s+)?rectangular\s+(?:window\s+)?opening|other\s+(?:objects|walls))";
fn reaffirmation(s: &str) -> bool {
    re!(&format!(r"^(?:保持|保留)\s*{CN_KEEP_TERM}(?:\s*(?:以及|及|和|与)?\s*{CN_KEEP_TERM})*(?:\s*(?:都|均)?(?:保持)?不变)?$")).is_match(s)
        || re!(&format!(r"^{CN_KEEP_TERM}(?:\s*(?:以及|及|和|与)?\s*{CN_KEEP_TERM})*\s*(?:都|均)?(?:保持)?不变$")).is_match(s)
        || re!(&format!(r"^(?:and\s+)?(?:keep|preserve|maintain|do\s+not\s+change)\s+(?:the\s+)?{EN_KEEP_TERM}(?:\s+(?:and\s+)?(?:the\s+)?{EN_KEEP_TERM})*(?:\s+(?:unchanged|intact))?$")).is_match(s)
}
fn separate_reaffirmation(text: &str) -> &str {
    let split = re!(&format!(
        r"保持|保留|{CN_KEEP_TERM}|(?-u:\b)(?:and\s+)?(?:keep|preserve|maintain|do\s+not\s+change)(?-u:\b)"
    ));
    for m in split.find_iter(text) {
        if reaffirmation(text[m.start()..].trim()) {
            return text[..m.start()].trim();
        }
    }
    text
}

fn sign(s: &str) -> f64 {
    if matches!(s, "-" | "负" | "negative" | "minus") {
        -1.
    } else {
        1.
    }
}

/// Generates a requested edit only. In particular, W2's syntactically valid
/// 6m move cannot be called “conflict” here; the wall/opening and target bounds
/// are unknown until a real host binding. No current host capability is implied.
pub fn plan_move_opening(input: &str) -> OpeningPlan {
    if input.len() > MAX_INPUT * 4
        || input.encode_utf16().count() > MAX_INPUT
        || input.contains('\0')
    {
        return invalid("窗洞移动指令超过本地规划预算或含非法字符。");
    }
    let width = normalize_width(input);
    if re!(r"[0-9]\s*[,，]\s*[0-9]").is_match(&width) {
        return invalid("请使用不带逗号分隔符的明确数字。");
    }
    let text = normalize(&width);
    let verb = re!(r"整体(?:移动|平移|移)|移动|平移|(?-u:\b)(?:move|translate)(?-u:\b)");
    let window = re!(r"窗洞|窗户洞口|(?-u:\b)(?:window\s+opening|opening)(?-u:\b)");
    if !verb.is_match(&text) || !window.is_match(&text) {
        return unknown();
    }
    let main = separate_reaffirmation(&text);
    if re!(r"保持|保留|尺寸|窗台|边界|轮廓|扩大|缩小|加宽|减小|改宽|改高|升高|降低|改变|改动|调整|所有|全部|多个|多选|每个|复制|裁剪|切割|开新洞|阵列|旋转|缩放|删除|布尔|局部坐标|工作平面|构造平面|绝对坐标|到世界|至世界|绕过确认|不用确认|直接提交|直接写入|(?-u:\b)(?:keep|preserve|maintain|change|resize|widen|narrow|raise|lower|size|dimensions|sill|boundary|envelope|all|each|multiple|copy|cut|array|rotate|scale|delete|local|cplane|absolute|commit|overwrite)(?-u:\b)").is_match(main) { return unsupported(); }
    if verb.find_iter(main).count() != 1 {
        return invalid("只允许一次窗洞相对平移。");
    }
    let mut work = verb.replace(main, " ").into_owned();

    // A target noun alone is not a binding. No wall IDs, nearest-center
    // selection, geometry coordinates or model-provided identity accepted.
    let target = re!(
        r"(?:唯一|单个)?(?:已选中的|选中的|已选中|选中|所选(?:的)?)(?:单个|唯一)?(?:墙体|墙)(?:的|内|所属)?(?:唯一|单个|一个)?(?:矩形)?(?:贯穿)?(?:窗洞|窗户洞口)|(?-u:\b)(?:the\s+)?(?:single\s+|only\s+)?(?:rectangular\s+)?window\s+opening\s+(?:in|of)\s+(?:the\s+)?(?:single\s+)?selected\s+wall(?-u:\b)|(?-u:\b)(?:the\s+)?selected\s+wall's\s+(?:single\s+|only\s+)?(?:rectangular\s+)?window\s+opening(?-u:\b)"
    );
    let targets = target.find_iter(&work).count();
    if targets > 1 {
        return invalid("只允许单个选中墙所属唯一窗洞。");
    }
    work = target.replace_all(&work, " ").into_owned();
    if targets == 0 {
        let generic = re!(r"窗洞|窗户洞口|(?-u:\b)window\s+opening(?-u:\b)");
        if generic.find_iter(&work).count() != 1 {
            return unknown();
        }
        work = generic.replace(&work, " ").into_owned();
    }

    let world = re!(r"世界(?:坐标(?:系)?)?|全局(?:坐标(?:系)?)?|(?-u:\b)(?:world|global)(?-u:\b)");
    let worlds = world.find_iter(&work).count();
    if worlds > 1 {
        return invalid("只能指定一个世界方向。");
    }
    work = world.replace_all(&work, " ").into_owned();
    let mut dirs = Vec::new();
    work =
        re!(r"([+-]|正|负|(?-u:\b)(?:positive|negative|plus|minus)(?-u:\b))\s*([xyz])(?:\s*轴)?")
            .replace_all(&work, |c: &Captures<'_>| {
                if work[c.get(0).unwrap().end()..]
                    .chars()
                    .next()
                    .is_some_and(|x| x.is_ascii_alphanumeric())
                {
                    return c[0].to_owned();
                }
                dirs.push((c[2].to_owned(), sign(&c[1])));
                " ".into()
            })
            .into_owned();
    work=re!(r"(?-u:\b)([xyz])(?-u:\b)\s*(?:轴)?\s*(正|负|(?:positive|negative|plus|minus)(?-u:\b))(?:\s*(?:方向|向))?")
        .replace_all(&work,|c:&Captures<'_>|{ dirs.push((c[1].to_owned(),sign(&c[2]))); " " }).into_owned();
    let unsigned_re = re!(r"(?-u:\b)([xyz])(?-u:\b)(?:\s*轴)?");
    let unsigned = unsigned_re
        .captures_iter(&work)
        .map(|c| c[1].to_owned())
        .collect::<Vec<_>>();
    if dirs.len() + unsigned.len() > 1 {
        return invalid("方向不唯一。");
    }
    if dirs.iter().any(|(a, _)| a != "x") || unsigned.iter().any(|a| a != "x") {
        return unsupported();
    }
    work = unsigned_re.replace_all(&work, " ").into_owned();

    let mut lengths = Vec::new();
    work = re!(&format!("({NUMBER})\\s*({LENGTH_UNIT})"))
        .replace_all(&work, |c: &Captures<'_>| {
            if work[c.get(0).unwrap().end()..]
                .chars()
                .next()
                .is_some_and(|x| x.is_ascii_alphanumeric())
            {
                return c[0].to_owned();
            }
            lengths.push((c[1].to_owned(), c[2].to_owned()));
            " ".into()
        })
        .into_owned();
    if lengths.len() > 1 {
        return invalid("窗洞移动距离不唯一。");
    }
    let distance = if let Some((n, u)) = lengths.first() {
        let Some(v) = to_mm(n, u) else {
            return invalid("移动距离须为可表示的正数，方向由世界轴符号指定。");
        };
        Some(v)
    } else {
        None
    };
    let bare = re!(NUMBER);
    let count = bare.find_iter(&work).count();
    if count > 1 || count == 1 && distance.is_some() {
        return invalid("距离不唯一或数字格式不受支持。");
    }
    if count == 1 {
        if to_mm(bare.find(&work).unwrap().as_str(), "mm").is_none() {
            return invalid("移动距离须为可表示的正数。");
        }
        work = bare.replace(&work, " ").into_owned();
    }
    work = re!(r"将|把|请|帮我|给我|仅|只|沿着|沿|朝|方向|向|距离")
        .replace_all(&work, " ")
        .into_owned();
    work=re!(r"(?-u:\b)(?:please|the|a|an|only|along|toward|towards|direction|axis|by|in|distance|of)(?-u:\b)")
        .replace_all(&work," ").into_owned();
    if !work.trim().is_empty() {
        return unknown();
    }
    let mut fields = Vec::new();
    if targets != 1 {
        fields.push("selection".into());
    }
    if worlds != 1 || dirs.len() != 1 {
        fields.push("direction".into());
    }
    if distance.is_none() {
        fields.push("distance".into());
    }
    if !fields.is_empty() {
        return OpeningPlan::Clarify {
        fields,
        message:"请明确选中的单个墙及其唯一矩形贯穿窗洞、有符号世界X方向和相对距离（米/毫米）；宿主仍须验证这些关系。".into(),
        model_calls:0
    };
    }
    let intent = MoveOpeningIntent::new([dirs[0].1 * distance.unwrap(), 0., 0.]);
    if let Err(e) = validate_move_opening(&intent) {
        return refuse(e.code, e.message);
    }
    OpeningPlan::Proposal {
        intent,
        model_calls: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W1: &str =
        "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。";
    const W2: &str =
        "把选中墙的窗洞沿世界 +X 整体移 6 米，保持单个四边封闭的窗洞、原尺寸和墙外边界。";
    fn proposal(s: &str, x: f64) {
        assert_eq!(
            plan_move_opening(s),
            OpeningPlan::Proposal {
                intent: MoveOpeningIntent::new([x, 0., 0.]),
                model_calls: 0
            },
            "{s}"
        );
    }
    #[test]
    fn original_w1_w2_both_intents_not_geometry_results() {
        proposal(W1, 600.);
        proposal(W2, 6000.);
        assert!(matches!(
            crate::move_planner::plan_move(W1),
            crate::move_planner::MovePlan::Refuse {
                code: ErrorCode::Unsupported,
                ..
            }
        ));
        assert!(matches!(
            crate::move_planner::plan_move(W2),
            crate::move_planner::MovePlan::Refuse {
                code: ErrorCode::Unsupported,
                ..
            }
        ));
    }
    #[test]
    fn independent_language_and_units() {
        proposal(
            "请将所选墙的唯一矩形窗洞沿世界负X方向移动零点六米，保持窗台高度与墙外边界。",
            -600.,
        );
        proposal("Move the single rectangular window opening in the selected wall by 0.6 metres along world +X; keep the wall outer boundary and sill height unchanged.",600.);
        proposal("Translate the selected wall's only window opening along world X minus by 12.5 mm; preserve opening dimensions.",-12.5);
        proposal("把已选中的墙体的窗洞平移六百毫米沿世界＋Ｘ。", 600.);
        proposal("移动选中墙窗洞沿世界+X方向600毫米。", 600.);
    }
    #[test]
    fn clarification_and_ordinary_moves() {
        for (s, expected) in [
            ("将选中墙的窗洞平移600毫米", vec!["direction"]),
            ("移动选中墙的窗洞沿世界X方向600毫米", vec!["direction"]),
            ("移动选中墙的窗洞沿世界+X方向600", vec!["distance"]),
            ("移动窗洞沿世界+X方向600毫米", vec!["selection"]),
        ] {
            let OpeningPlan::Clarify {
                fields,
                model_calls,
                ..
            } = plan_move_opening(s)
            else {
                panic!("{s}: {:?}", plan_move_opening(s))
            };
            assert_eq!(fields, expected);
            assert_eq!(model_calls, 0);
        }
        for s in [
            "将选中的柱沿世界 +X 方向移动 600 毫米。",
            "把选中的柱排一排。",
            "沿世界+X方向移动选中的墙600毫米。",
            "根据CAD重建窗洞。",
        ] {
            assert!(
                matches!(
                    plan_move_opening(s),
                    OpeningPlan::Unrecognized { model_calls: 0, .. }
                ),
                "{s}"
            );
        }
    }
    #[test]
    fn contradictory_preservation_and_unsupported_compounds_never_propose() {
        for s in [
            "将选中墙的窗洞沿世界+X平移600毫米，同时扩大洞口尺寸。",
            "将选中墙的窗洞沿世界+X平移600毫米，保持墙外边界但降低窗台高度。",
            "将选中墙的窗洞沿世界+X平移600毫米，墙外边界不用保持不变。",
            "Move the window opening in the selected wall by 600 mm along world +X; keep sill height unchanged but resize opening.",
            "将选中墙的窗洞沿世界+Z移动600毫米。",
            "移动选中墙的窗洞到世界+X方向600毫米。",
            "移动选中墙的窗洞沿世界+X方向600毫米并复制。",
            "移动所有选中墙的窗洞沿世界+X方向600毫米。",
            "移动选中墙的窗洞沿世界+X方向600毫米不用确认。",
        ] {
            assert!(matches!(plan_move_opening(s),OpeningPlan::Refuse{code:ErrorCode::Unsupported,model_calls:0,..}),"{s}: {:?}",plan_move_opening(s));
        }
        for s in [
            "不要移动选中墙的窗洞沿世界+X方向600毫米。",
            "移动选中墙的窗洞沿世界+X方向600毫米700毫米。",
            "移动选中墙的窗洞沿世界+X方向-600毫米。",
            "移动选中墙的窗洞沿世界+X方向0毫米。",
            "移动选中墙的窗洞沿世界+X方向1,000毫米。",
            "移动选中墙的窗洞沿世界+X方向1e9毫米。",
            "移动选中墙的窗洞沿世界+X方向.6.5毫米。",
            "移动选中墙的窗洞沿世界+X方向9007199254740992毫米。",
            "移动选中墙的窗洞沿世界+X方向600毫米，墙体也一起移动。",
        ] {
            assert!(
                !matches!(plan_move_opening(s), OpeningPlan::Proposal { .. }),
                "{s}"
            );
        }
    }
}
