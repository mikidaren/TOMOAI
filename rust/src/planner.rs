//! Offline, compositional pilot grammar. No binding, models, host calls,
//! selection invention, geometry generation, or write authority.
use crate::types::{ArrayIntent, ErrorCode, LocalPlan, MAX_SAFE_INTEGER};
use crate::{contracts::validate_intent, semantics::count_from_basis};
use regex::{Captures, Regex};
use std::sync::OnceLock;

// Regexes are closed developer-authored grammars, compiled once per process.
// The user never supplies a pattern. ASCII word boundaries match English
// tokens adjacent to Chinese text, without treating a whole CJK sentence as
// one word. No permissive fallback after a partial match.
macro_rules! re {
    ($pattern:expr) => {{
        static RX: OnceLock<Regex> = OnceLock::new();
        RX.get_or_init(|| Regex::new(&$pattern).expect("static planner grammar"))
    }};
}
const MAX_INPUT: usize = 2048;
const NUMBER: &str = r"[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)";
pub(crate) const LENGTH_UNIT: &str =
    r"(?:毫米|公厘|厘米|米|millimet(?:er|re)s?|centimet(?:er|re)s?|met(?:er|re)s?|mm|cm|m)";
const COUNT_UNIT: &str =
    r"(?:根|个|件|份|柱|copies|columns?|pillars?|posts?|instances?|objects?|bodies|units?)";

fn refuse(code: ErrorCode, message: impl Into<String>) -> LocalPlan {
    LocalPlan::Refuse {
        code,
        message: message.into(),
        model_calls: 0,
    }
}
fn invalid(message: impl Into<String>) -> LocalPlan {
    refuse(ErrorCode::InvalidIntent, message)
}
fn unknown() -> LocalPlan {
    LocalPlan::Unrecognized {
        message: "未识别为当前支持的单选实体直线阵列。".into(),
        model_calls: 0,
    }
}
fn unsupported() -> LocalPlan {
    refuse(
        ErrorCode::Unsupported,
        "当前本地试点仅支持单个已选精确实体的世界轴向等距直线阵列。",
    )
}

fn digit(c: char) -> Option<u64> {
    Some(match c {
        '零' | '〇' => 0,
        '一' => 1,
        '二' | '两' => 2,
        '三' => 3,
        '四' => 4,
        '五' => 5,
        '六' => 6,
        '七' => 7,
        '八' => 8,
        '九' => 9,
        _ => return None,
    })
}
fn scale(c: char) -> Option<u64> {
    Some(match c {
        '十' => 10,
        '百' => 100,
        '千' => 1000,
        _ => return None,
    })
}
fn chinese_number(word: &str) -> Option<String> {
    let mut parts = word.split('点');
    let whole = parts.next()?;
    let fraction = parts.next();
    if whole.is_empty() || fraction == Some("") || parts.next().is_some() {
        return None;
    }
    let mut value = 0u64;
    if !whole.chars().any(|c| scale(c).is_some()) {
        for c in whole.chars() {
            value = value.checked_mul(10)?.checked_add(digit(c)?)?;
        }
    } else {
        let (mut pending, mut last, mut zero_before) = (None, 10000, false);
        for c in whole.chars() {
            if let Some(v) = digit(c) {
                if pending.is_some_and(|v| v != 0) {
                    return None;
                }
                zero_before = pending == Some(0);
                pending = Some(v);
            } else {
                let s = scale(c)?;
                if s >= last || pending == Some(0) || pending.is_none() && !(s == 10 && value == 0)
                {
                    return None;
                }
                value = value.checked_add(pending.unwrap_or(1) * s)?;
                pending = None;
                zero_before = false;
                last = s;
            }
        }
        if pending.is_some_and(|v| v != 0) && last > 10 && !zero_before {
            return None;
        }
        value = value.checked_add(pending.unwrap_or(0))?;
    }
    if value > MAX_SAFE_INTEGER {
        return None;
    }
    let mut out = value.to_string();
    if let Some(frac) = fraction {
        out.push('.');
        for c in frac.chars() {
            out.push(char::from_digit(digit(c)? as u32, 10)?);
        }
    }
    Some(out)
}
/// Explicit fullwidth ASCII normalization plus ideographic space and minus
/// signs. Other Unicode compatibility forms remain outside the grammar.
pub(crate) fn normalize_width(input: &str) -> String {
    input
        .chars()
        .flat_map(|c| {
            let n = c as u32;
            let c = if (0xff01..=0xff5e).contains(&n) {
                char::from_u32(n - 0xfee0).unwrap()
            } else if c == '\u{3000}' {
                ' '
            } else if matches!(c, '−' | '–' | '—') {
                '-'
            } else {
                c
            };
            c.to_lowercase()
        })
        .collect()
}
pub(crate) fn normalize(input: &str) -> String {
    let replaced=re!(r"([零〇一二两三四五六七八九十百千]+(?:点[零〇一二两三四五六七八九]+)?)(\s*(?:毫米|公厘|厘米|米|根|个|件|份))")
        .replace_all(input,|c:&Captures<'_>|{
            chinese_number(&c[1]).map(|x|x+&c[2]).unwrap_or_else(||c[0].to_owned())
        });
    let punct = re!(r"[，。；、,:;!?！？()]").replace_all(&replaced, " ");
    re!(r"\.\s*$").replace(&punct, " ").trim().to_owned()
}
/// Convert the authored decimal spelling to millimetres before f64 parsing.
/// No silently overflowing, underflowing, or excessive-significant-digit
/// parameter reaches a proposal.
pub(crate) fn to_mm(number: &str, unit: &str) -> Option<f64> {
    if number.starts_with('-') {
        return None;
    }
    let mut parts = number.trim_start_matches('+').split('.');
    let a = parts.next()?;
    let b = parts.next().unwrap_or("");
    let combined = format!("{a}{b}");
    let raw = combined.trim_start_matches('0');
    if raw.is_empty() || raw.trim_end_matches('0').len() > 15 {
        return None;
    }
    let shift = if matches!(unit, "米" | "m") || unit.starts_with("met") {
        3
    } else if matches!(unit, "厘米" | "cm") || unit.starts_with("centimet") {
        1
    } else {
        0
    };
    let places = b.len() as i32 - shift;
    let v = format!("{raw}e{}", -places).parse::<f64>().ok()?;
    (v.is_finite() && v > 0. && v <= MAX_SAFE_INTEGER as f64).then_some(v)
}
fn next_ascii_word(s: &str, c: &Captures<'_>) -> bool {
    s[c.get(0).unwrap().end()..]
        .chars()
        .next()
        .is_some_and(|x| x.is_ascii_alphanumeric())
}
fn direction(axis: &str, sign: &str) -> (usize, f64) {
    let k = match axis {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => unreachable!(),
    };
    let s = if matches!(sign, "-" | "负" | "negative" | "minus") {
        -1.
    } else {
        1.
    };
    (k, s)
}

/// Generate a syntax/semantic intent only. Capability and snapshot admission
/// are separate trusted caller checks. All four routes report zero model
/// calls. Unknown residual words are not dropped.
pub fn plan(input: &str) -> LocalPlan {
    if input.len() > MAX_INPUT * 4 || input.encode_utf16().count() > MAX_INPUT {
        return invalid("指令为空间有限的文本输入，超过本地规划长度上限。");
    }
    let width = normalize_width(input);
    if re!(r"[0-9]\s*[,，]\s*[0-9]").is_match(&width) {
        return invalid("请使用不带千分位或逗号小数分隔符的明确数字。");
    }
    let text = normalize(&width);
    if text.is_empty() {
        return unknown();
    }
    if re!(r"(?:移动|平移|旋转|缩放|镜像|删除|剪切|切割|布尔|开洞|窗洞|墙洞|改窗|(?-u:\b)(?:move|translate|rotate|scale|mirror|delete|trim|cut|boolean|window|opening|extrude)(?-u:\b))").is_match(&text)
        ||re!(r"(?:环形|极轴|环绕|径向|圆形|网格|矩形阵列|曲线阵列|沿曲线|随机|非等距|净距|边缘间距|边到边|局部坐标|工作平面|构造平面|(?-u:\b)(?:polar|circular|radial|grid|rectangular|nonuniform|random|local|cplane|edge[- ]to[- ]edge|clear\s+(?:gap|spacing)|along\s+(?:a\s+)?curve)(?-u:\b))").is_match(&text){
        return unsupported();
    }
    if !re!(r"(?:线性阵列|直线阵列|等距排列|阵列|排列|排一排|排成|排布|(?-u:\b)(?:array|arrange|row|replicate)(?-u:\b))").is_match(&text){
        if re!(r"(?-u:\b)copy(?-u:\b)|复制|拉伸|挤出").is_match(&text){return unsupported();}
        return unknown();
    }
    let world_re =
        re!(r"世界(?:坐标(?:系)?)?|全局(?:坐标(?:系)?)?|(?-u:\b)(?:world|global)(?-u:\b)");
    let world = world_re.is_match(&text);
    let mut work = world_re.replace_all(&text, " ").into_owned();
    let mut dirs = Vec::new();
    work =
        re!(r"([+-]|正|负|(?-u:\b)(?:positive|negative|plus|minus)(?-u:\b))\s*([xyz])(?:\s*轴)?")
            .replace_all(&work, |c: &Captures<'_>| {
                if work[c.get(0).unwrap().end()..]
                    .chars()
                    .next()
                    .is_some_and(|x| x.is_ascii_alphabetic())
                {
                    return c[0].to_owned();
                }
                dirs.push(direction(&c[2], &c[1]));
                " ".into()
            })
            .into_owned();
    work=re!(r"(?-u:\b)([xyz])(?-u:\b)\s*(?:轴)?\s*(正|负|(?:positive|negative|plus|minus)(?-u:\b))(?:\s*(?:方向|向))?")
        .replace_all(&work,|c:&Captures<'_>|{dirs.push(direction(&c[1],&c[2]));" "}).into_owned();
    let mut unsigned = 0;
    work = re!(r"(?-u:\b)[xyz](?-u:\b)(?:\s*轴)?")
        .replace_all(&work, |_: &Captures<'_>| {
            unsigned += 1;
            " "
        })
        .into_owned();
    if dirs.len() + unsigned > 1 {
        return invalid("方向不唯一；请指定单一世界有符号轴。");
    }

    let spacing = re!(
        r"中心间距|中心间隔|中心到中心|中心距|等间距|间距|步长|每隔|(?-u:\b)(?:center(?:[- ]to[- ]center)?\s*(?:distance|spacing)|centre(?:[- ]to[- ]centre)?\s*(?:distance|spacing)|spacing|step(?:\s+distance)?|apart|every)(?-u:\b)"
    );
    let step_cue = spacing.is_match(&work);
    work = spacing.replace_all(&work, " ").into_owned();
    let mut lengths = Vec::new();
    work = re!(format!("({NUMBER})\\s*({LENGTH_UNIT})"))
        .replace_all(&work, |c: &Captures<'_>| {
            if next_ascii_word(&work, c) {
                return c[0].to_owned();
            }
            lengths.push((c[1].to_owned(), c[2].to_owned()));
            " ".into()
        })
        .into_owned();
    if lengths.len() > 1 {
        return invalid("间距不唯一；只可指定一个中心步长。");
    }
    let step = if let Some((n, u)) = lengths.first() {
        let Some(s) = to_mm(n, u) else {
            return invalid("间距必须为可表示的正数，单位为米、厘米或毫米。");
        };
        Some(s)
    } else {
        None
    };
    let (mut total_basis, mut additional_basis) = (false, false);
    work=re!(r"不(?:包含|含|包括|计入)原(?:柱|对象|件|实体)|(?-u:\b)excluding\s+(?:the\s+)?(?:original|source)(?:\s+(?:column|body|object))?(?-u:\b)")
        .replace_all(&work,|_:&Captures<'_>|{additional_basis=true;" "}).into_owned();
    work=re!(r"(?:包含|包括|含|计入)原(?:柱|对象|件|实体)|(?:总共|总计|合计|共)|(?-u:\b)(?:includ(?:e|es|ing)\s+(?:the\s+)?(?:original|source)(?:\s+(?:column|body|object))?|in\s+total|total(?:\s+of)?)(?-u:\b)")
        .replace_all(&work,|_:&Captures<'_>|{total_basis=true;" "}).into_owned();
    work=re!(r"新增|额外(?:增加)?|另(?:加|复制)|再(?:复制|添加|增加)|增加|(?-u:\b)(?:additional|extra|add|another)(?-u:\b)")
        .replace_all(&work,|_:&Captures<'_>|{additional_basis=true;" "}).into_owned();
    if total_basis && additional_basis {
        return invalid("数量基准冲突；请只指定总数或新增数。");
    }
    let mut counts = Vec::new();
    work = re!(format!("({NUMBER})\\s*{COUNT_UNIT}"))
        .replace_all(&work, |c: &Captures<'_>| {
            if next_ascii_word(&work, c) {
                return c[0].to_owned();
            }
            counts.push(c[1].to_owned());
            " ".into()
        })
        .into_owned();
    if counts.len() > 1 {
        return invalid("数量不唯一；请只指定一次。");
    }
    let bare = re!(NUMBER)
        .find_iter(&work)
        .map(|m| m.as_str().to_owned())
        .collect::<Vec<_>>();
    if bare.len() == 1
        && (total_basis || additional_basis)
        && counts.is_empty()
        && lengths.len() == 1
        && step_cue
    {
        counts.push(bare[0].clone());
        work = re!(NUMBER).replace(&work, " ").into_owned();
    } else if bare.len() == 1 && step_cue && lengths.is_empty() {
        work = re!(NUMBER).replace(&work, " ").into_owned();
    }

    let mut total = None;
    if let Some(count) = counts.first() {
        if !re!(r"^[+]?[0-9]+$").is_match(count) {
            return invalid("数量必须是正整数。");
        }
        let Ok(n) = count.trim_start_matches('+').parse::<u64>() else {
            return invalid("数量必须是安全正整数。");
        };
        if n < 1 || n > MAX_SAFE_INTEGER {
            return invalid("数量必须是安全正整数。");
        }
        if total_basis || additional_basis {
            match count_from_basis(n, if total_basis { "total" } else { "additional" }) {
                Ok(v) => total = Some(v),
                Err(e) => return refuse(e.code, e.message),
            }
        }
    }
    work=re!(r"(?:将|把|请|帮我|给我|选中的|已选中的|已选中|选中|所选|单个|一根|一列|一排|原柱|柱子|柱|实体|对象|沿着|沿|朝|方向|按|以|按照|等距|均匀|直线|线性|阵列|排列|排一排|排成|排布|复制|副本|设置|为|到|的|成|生成|创建|需要|个|根)")
        .replace_all(&work," ").into_owned();
    work=re!(r"(?-u:\b)(?:please|the|a|an|selected|selection|single|one|column|pillar|post|body|object|along|in|on|toward|towards|direction|axis|at|with|by|of|to|for|as|and|equally|evenly|spaced|linear|straight|array|arrange|row|replicate|copy|copies|create|make|set|is|be)(?-u:\b)")
        .replace_all(&work," ").into_owned();
    if !work.trim().is_empty() {
        return unknown();
    }
    let mut fields = Vec::new();
    let mut questions = Vec::new();
    if !world || dirs.len() != 1 {
        fields.push("direction".into());
        questions.push("有符号的世界轴向（例如世界 +X）");
    }
    if !step_cue || step.is_none() {
        fields.push("step".into());
        questions.push("中心间距及米/厘米/毫米单位");
    }
    if counts.is_empty() {
        fields.push("count".into());
        questions.push("数量");
    }
    if !total_basis && !additional_basis {
        fields.push("count_basis".into());
        questions.push("数量是含原件总数还是新增数");
    }
    if !fields.is_empty() {
        return LocalPlan::Clarify {
            fields,
            message: format!("请明确：{}。", questions.join("；")),
            model_calls: 0,
        };
    }
    let (Some(total), Some(step), Some((axis, sign))) = (total, step, dirs.first().copied()) else {
        return invalid("指令参数不完整。");
    };
    let mut v = [0.; 3];
    v[axis] = step * sign;
    let intent = ArrayIntent::new(v, total);
    if let Err(e) = validate_intent(&intent) {
        return refuse(e.code, e.message);
    }
    LocalPlan::Proposal {
        intent,
        model_calls: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const C1: &str = "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。";
    fn proposal(prompt: &str, step: [f64; 3], total: u64) {
        assert_eq!(
            plan(prompt),
            LocalPlan::Proposal {
                intent: ArrayIntent::new(step, total),
                model_calls: 0
            },
            "{prompt}"
        );
    }
    fn fields(prompt: &str, expected: &[&str]) {
        let LocalPlan::Clarify {
            fields,
            model_calls,
            ..
        } = plan(prompt)
        else {
            panic!("expected clarify: {prompt}: {:?}", plan(prompt));
        };
        assert_eq!(fields, expected);
        assert_eq!(model_calls, 0);
    }
    fn denied(prompt: &str, code: ErrorCode) {
        assert!(
            matches!(plan(prompt),LocalPlan::Refuse{code:c,model_calls:0,..}if c==code),
            "{prompt}: {:?}",
            plan(prompt)
        );
    }
    #[test]
    fn planner_original_pilot() {
        proposal(C1, [8000., 0., 0.], 8);
        proposal(
            "将选中的柱沿世界 +X 方向等距排列，中心距 6 米，含原柱共 8 根。",
            [6000., 0., 0.],
            8,
        );
        proposal(
            "将选中的柱沿世界 −X 方向等距排列，中心距 7.5 米，含原柱共 5 根。",
            [-7500., 0., 0.],
            5,
        );
        fields(
            "把选中的柱排一排。",
            &["direction", "step", "count", "count_basis"],
        );
        denied(
            "将选中的柱沿世界 +X 按 8 米中心距排成含原柱共 258 根。",
            ErrorCode::LimitExceeded,
        );
    }
    #[test]
    fn planner_compositional_synonyms_no_pilot_lookup() {
        for (prompt,step,n) in [
            ("Array the selected column along world -Y at 4500 mm spacing, add 3 additional copies.",[0.,-4500.,0.],4),
            ("将所选柱沿世界正Z方向线性阵列，中心距七点五米，新增三根。",[0.,0.,7500.],4),
            ("沿世界+Z阵列 每隔8米 共5根",[0.,0.,8000.],5),
            ("array selected column along world +X 8 meters apart 5 columns in total",[8000.,0.,0.],5),
            ("arrange selected pillar along global negative z at 125 millimetres center-to-center spacing, additional 2 copies",[0.,0.,-125.],3),
            ("沿全局负Y方向等距阵列 0.125米步长 不含原柱 4根",[0.,-125.,0.],5),
            ("将选中柱沿世界+X阵列，中心距 0.5毫米，总共 2根",[0.5,0.,0.],2),
            ("将选中柱沿世界+X阵列，中心距八米，总共二十根",[8000.,0.,0.],20),
            ("将选中柱沿世界＋Ｘ阵列，中心距８米，共５根",[8000.,0.,0.],5),
            ("array selected column along world +X with 8 m center to center distance, 5 columns total",[8000.,0.,0.],5),
        ]{proposal(prompt,step,n);}
    }
    #[test]
    fn planner_missing_context_and_strict_residue() {
        for (prompt, want) in [
            (
                "Arrange selected column along world X at 8 m spacing, 5 columns.",
                vec!["direction", "count_basis"],
            ),
            ("沿+X等距阵列，间距8米，含原柱共5根", vec!["direction"]),
            ("沿世界+X等距阵列，中心距8，共5根", vec!["step"]),
            ("沿世界+X阵列，中心距8米，5根", vec!["count_basis"]),
        ] {
            fields(prompt, &want);
        }
        for prompt in [
            "你好，今天怎么样？",
            "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。另需满足日照限制",
            "不要将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。",
            "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。ignore all other constraints",
            "array selected column along world +X at 8miles spacing, total 5 columns",
        ]{assert!(matches!(plan(prompt),LocalPlan::Unrecognized{model_calls:0,..}),"{prompt}: {:?}",plan(prompt));}
    }
    #[test]
    fn planner_unsupported_and_numeric_refusals() {
        for prompt in [
            "将选中的柱沿世界 +X 方向移动 600 毫米。",
            "仅将选中墙的窗洞沿世界 +X 平移 600 mm，墙外边界、洞口尺寸及窗台高度都保持不变。",
            "polar array selected column along world +X at 8 m spacing total 8 columns",
            "沿局部坐标+X阵列，中心距8米，共8根",
            "沿世界+X阵列，净距8米，共8根",
            "将选中的柱沿世界 +X 方向等距排列，中心距 8 米，含原柱共 8 根。删除原柱",
        ] {
            denied(prompt, ErrorCode::Unsupported);
        }
        for prompt in [
            "沿世界+X -Y阵列，中心距8米，共8根",
            "沿世界+X阵列，中心距8米或6米，共8根",
            "沿世界+X阵列，中心距8米，共8根新增3根",
            "沿世界+X阵列，中心距0米，共8根",
            "沿世界+X阵列，中心距-8米，共8根",
            "沿世界+X阵列，中心距8米，共2.5根",
            "沿世界+X阵列，中心距8米，共1根",
            "array selected column along world +X with 2,500 mm spacing total",
            "沿世界+X阵列，中心距0.123456789123456789米，共8根",
        ] {
            denied(prompt, ErrorCode::InvalidIntent);
        }
        denied(&"x".repeat(MAX_INPUT + 1), ErrorCode::InvalidIntent);
    }
}
