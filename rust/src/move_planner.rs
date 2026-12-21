//! Offline C4 intent syntax only. A proposal cannot bind an entity, mutate a
//! host, grant confirmation, or authorize moving a subobject.
use crate::{
    move_contract::{validate_move, MoveIntent},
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
        RX.get_or_init(|| Regex::new($p).expect("static move planner grammar"))
    }};
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MovePlan {
    Proposal {
        intent: MoveIntent,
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

fn refuse(code: ErrorCode, message: impl Into<String>) -> MovePlan {
    MovePlan::Refuse {
        code,
        message: message.into(),
        model_calls: 0,
    }
}
fn invalid(message: &str) -> MovePlan {
    refuse(ErrorCode::InvalidIntent, message)
}
fn unsupported() -> MovePlan {
    refuse(ErrorCode::Unsupported,
        "当前移动试点仅支持单个已选完整精确实体，按有符号世界轴相对平移；不移动窗洞、子对象或多选对象，不接受局部坐标、绝对定位或复合编辑。")
}
fn unknown() -> MovePlan {
    MovePlan::Unrecognized {
        message: "未识别为当前支持的单选完整实体世界轴向平移。".into(),
        model_calls: 0,
    }
}
fn direction(a: &str, s: &str) -> (usize, f64) {
    let axis = match a {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => unreachable!(),
    };
    let sign = if matches!(s, "-" | "负" | "negative" | "minus") {
        -1.
    } else {
        1.
    };
    (axis, sign)
}

/// Bounded grammar. The separate trusted host still checks selection count,
/// editability, exactness, version, capabilities and confirmation. No entity
/// identity or geometry is inferred from the words “column” or “selected”.
pub fn plan_move(input: &str) -> MovePlan {
    if input.len() > MAX_INPUT * 4
        || input.encode_utf16().count() > MAX_INPUT
        || input.contains('\0')
    {
        return invalid("移动指令超过本地规划长度上限或含非法字符。");
    }
    let width = normalize_width(input);
    if re!(r"[0-9]\s*[,，]\s*[0-9]").is_match(&width) {
        return invalid("请使用不带逗号分隔符的明确数字。");
    }
    let text = normalize(&width);
    let verb = re!(r"整体(?:移动|平移|移)|移动|平移|(?-u:\b)(?:move|translate)(?-u:\b)");
    if !verb.is_match(&text) {
        return unknown();
    }
    // Explicit exclusions first. The entire grammar must then be consumed;
    // modifiers, negation, target names and secondary actions never vanish.
    if re!(r"窗|洞|开口|边线|顶点|控制点|子对象|局部坐标|工作平面|构造平面|绝对坐标|移动到|平移到|移动至|平移至|到世界|至世界|多选|所有|全部|每根|复制|阵列|旋转|缩放|删除|切割|布尔|绕过确认|不用确认|直接提交|直接写入|(?-u:\b)(?:window|opening|hole|face|edge|vertex|control\s+point|local|cplane|absolute|all|each|multiple|copy|array|rotate|scale|delete|cut|boolean|commit|overwrite)(?-u:\b)|(?-u:\b)(?:move|translate)\s+to(?-u:\b)").is_match(&text) {
        return unsupported();
    }
    if verb.find_iter(&text).count() != 1 {
        return invalid("仅可指定一次相对平移。");
    }
    let mut work = verb.replace(&text, " ").into_owned();

    // Require a single explicit selection phrase for a proposal. A generic
    // object word remains only a clarification, never a selection binding.
    let selected = re!(
        r"(?:单个|一根)?(?:已选中的|选中的|已选中|选中|所选(?:的)?)(?:一根|单个)?(?:完整)?(?:柱子|柱|实体|对象)|(?-u:\b)(?:the\s+)?(?:single\s+)?selected\s+(?:column|pillar|post|body|object)(?-u:\b)"
    );
    let selections = selected.find_iter(&work).count();
    if selections > 1 {
        return invalid("只允许单个已选完整实体。");
    }
    work = selected.replace_all(&work, " ").into_owned();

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
                dirs.push(direction(&c[2], &c[1]));
                " ".into()
            })
            .into_owned();
    work = re!(r"(?-u:\b)([xyz])(?-u:\b)\s*(?:轴)?\s*(正|负|(?:positive|negative|plus|minus)(?-u:\b))(?:\s*(?:方向|向))?")
        .replace_all(&work, |c: &Captures<'_>| {dirs.push(direction(&c[1], &c[2])); " "}).into_owned();
    let unsigned_re = re!(r"(?-u:\b)[xyz](?-u:\b)(?:\s*轴)?");
    let unsigned = unsigned_re.find_iter(&work).count();
    if dirs.len() + unsigned > 1 {
        return invalid("方向不唯一；请指定单一世界有符号轴。");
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
        return invalid("移动距离不唯一。");
    }
    let distance = if let Some((n, u)) = lengths.first() {
        let Some(v) = to_mm(n, u) else {
            return invalid("移动距离必须为有限正数，方向由世界轴符号指定。");
        };
        Some(v)
    } else {
        None
    };
    // A single bare numeric distance is a missing-unit clarification, not
    // a millimetre default. Any extra numeric token is a conflict.
    let bare = re!(NUMBER);
    let bare_count = bare.find_iter(&work).count();
    if bare_count > 1 || bare_count == 1 && distance.is_some() {
        return invalid("移动距离不唯一或数字格式不受支持。");
    }
    if bare_count == 1 {
        let n = bare.find(&work).unwrap().as_str();
        if to_mm(n, "mm").is_none() {
            return invalid("移动距离必须为可表示的正数。");
        }
        work = bare.replace(&work, " ").into_owned();
    }

    // Only grammatical connective words are discarded. No 'to', positional
    // anchors, arbitrary names, negation, or unrecognized modifiers.
    if selections == 0 {
        let generic = re!(r"柱子|柱|实体|对象|(?-u:\b)(?:column|pillar|post|body|object)(?-u:\b)");
        if generic.find_iter(&work).count() > 1 {
            return invalid("只允许单个已选完整实体。");
        }
        work = generic.replace_all(&work, " ").into_owned();
    }
    work = re!(r"将|把|请|帮我|给我|仅|只|完整|沿着|沿|朝|方向|向|距离")
        .replace_all(&work, " ")
        .into_owned();
    work = re!(r"(?-u:\b)(?:please|the|a|an|single|only|entire|along|toward|towards|direction|axis|by|in|distance|of)(?-u:\b)")
        .replace_all(&work, " ").into_owned();
    if !work.trim().is_empty() {
        return unknown();
    }
    let mut fields = Vec::new();
    if selections != 1 {
        fields.push("selection".into());
    }
    if worlds != 1 || dirs.len() != 1 {
        fields.push("direction".into());
    }
    if distance.is_none() {
        fields.push("distance".into());
    }
    if !fields.is_empty() {
        return MovePlan::Clarify {
            fields,
            message: "请明确单个已选实体、有符号世界轴向（如世界 +X）、相对距离及米/毫米单位。"
                .into(),
            model_calls: 0,
        };
    }
    let (axis, sign) = dirs[0];
    let mut delta = [0.; 3];
    delta[axis] = distance.unwrap() * sign;
    let intent = MoveIntent::new(delta);
    if let Err(e) = validate_move(&intent) {
        return refuse(e.code, e.message);
    }
    MovePlan::Proposal {
        intent,
        model_calls: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const C4: &str = "将选中的柱沿世界 +X 方向移动 600 毫米。";
    fn proposal(s: &str, delta: [f64; 3]) {
        assert_eq!(
            plan_move(s),
            MovePlan::Proposal {
                intent: MoveIntent::new(delta),
                model_calls: 0
            },
            "{s}"
        );
    }
    fn clarify(s: &str, expected: &[&str]) {
        let MovePlan::Clarify {
            fields,
            model_calls,
            ..
        } = plan_move(s)
        else {
            panic!("{s}: {:?}", plan_move(s))
        };
        assert_eq!(fields, expected, "{s}");
        assert_eq!(model_calls, 0);
    }
    #[test]
    fn original_c4_and_variants() {
        proposal(C4, [600., 0., 0.]);
        proposal("请把所选柱沿世界负Y方向平移零点六米。", [0., -600., 0.]);
        proposal(
            "Move the selected column by 0.6 metres along world positive X.",
            [600., 0., 0.],
        );
        proposal(
            "Translate the selected body along global Z minus by 12.5 mm.",
            [0., 0., -12.5],
        );
        proposal(
            "移动已选中的实体，沿世界＋Ｚ方向１２５毫米。",
            [0., 0., 125.],
        );
        proposal("将所选柱沿世界 −X 方向移动 六百毫米。", [-600., 0., 0.]);
    }
    #[test]
    fn missing_fields_are_never_defaulted() {
        clarify("移动选中的柱", &["direction", "distance"]);
        clarify(
            "Move selected column along world X by 600 mm",
            &["direction"],
        );
        clarify("Move selected column along +X by 600 mm", &["direction"]);
        clarify("移动选中柱沿世界+X方向600", &["distance"]);
        clarify("沿世界+X方向移动柱600毫米", &["selection"]);
    }
    #[test]
    fn actual_w1_w2_and_other_subobjects_excluded() {
        for s in [
            "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。",
            "把选中墙的窗洞沿世界 +X 整体移 6 米，保持单个四边封闭的窗洞、原尺寸和墙外边界。",
            "Move the selected object's face by 600 mm along world +X.",
            "Move all selected columns by 600 mm along world +X.",
            "移动选中柱沿局部坐标+X方向600毫米",
            "移动选中柱到世界+X方向600毫米",
            "移动选中柱沿世界+X方向600毫米并复制",
        ] {
            assert!(
                matches!(
                    plan_move(s),
                    MovePlan::Refuse {
                        code: ErrorCode::Unsupported,
                        model_calls: 0,
                        ..
                    }
                ),
                "{s}: {:?}",
                plan_move(s)
            );
        }
        for s in [
            "不要移动选中柱沿世界+X方向600毫米",
            "Move selected column to world +X 600 mm",
            "Move selected column by 600 mm along world +X unless locked",
            "移动选中柱沿世界+X方向600厘米",
        ] {
            assert!(!matches!(plan_move(s), MovePlan::Proposal { .. }), "{s}");
        }
    }
    #[test]
    fn numeric_and_composite_conflicts_refuse_or_do_not_propose() {
        for s in [
            "移动选中柱沿世界+X -Y方向600毫米",
            "移动选中柱沿世界+X方向600毫米700毫米",
            "移动选中柱沿世界+X方向-600毫米",
            "移动选中柱沿世界+X方向0毫米",
            "移动选中柱沿世界+X方向1,000毫米",
            "移动选中柱沿世界+X方向1e9毫米",
            "移动选中柱沿世界+X方向.6.5毫米",
            "移动选中柱沿世界+X方向9007199254740992毫米",
        ] {
            assert!(!matches!(plan_move(s), MovePlan::Proposal { .. }), "{s}");
        }
        assert!(matches!(
            plan_move("把选中的柱排一排。"),
            MovePlan::Unrecognized { model_calls: 0, .. }
        ));
        assert!(matches!(
            crate::planner::plan(C4),
            crate::types::LocalPlan::Refuse {
                code: ErrorCode::Unsupported,
                ..
            }
        ));
        assert!(matches!(
            plan_move(&"a".repeat(2049)),
            MovePlan::Refuse {
                code: ErrorCode::InvalidIntent,
                ..
            }
        ));
    }
}
