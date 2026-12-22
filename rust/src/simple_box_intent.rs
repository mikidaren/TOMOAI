//! AI-side pure, whole-input recognition port. No geometry command,
//! selection, host authority or provider invocation.
use crate::planner::normalize_width;
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SimpleBoxRecognition {
    NotBox,
    ClarifyDimensions,
    UnsupportedCompound,
    Dimensions {
        width_m: f64,
        depth_m: f64,
        height_m: f64,
    },
}
use SimpleBoxRecognition::*;
macro_rules! rx {
    ($p:literal) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($p).expect("static box grammar"))
    }};
}
#[derive(Clone, Copy)]
struct Quantity {
    value: f64,
    unit_m: Option<f64>,
}
impl Quantity {
    fn metres(self, shared: Option<f64>) -> Option<f64> {
        let n = self.value * self.unit_m.or(shared)?;
        (n.is_normal() && n > 0. && n <= 1e6).then_some(n)
    }
}
fn trim_join(s: &str) -> &str {
    s.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | '、' | ':' | ';' | '，' | '：' | '；')
    })
}
fn quantity(s: &str) -> Option<(Quantity, &str)> {
    let s = s.trim_start();
    let v = rx!(r"^[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)(?:e[+-]?[0-9]+)?").find(s)?;
    let value = v.as_str().parse().ok()?;
    let mut tail = s[v.end()..].trim_start();
    let mut unit_m = None;
    if let Some(u) =
        rx!(r"^(?:(?:millimet|centimet|met)(?:ers?|res?)|mm|cm|m|feet|foot|ft|毫米|厘米|英尺|米)")
            .find(tail)
    {
        let r = &tail[u.end()..];
        let compact = r.strip_prefix('x').is_some_and(|r| {
            r.trim_start()
                .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
        });
        if compact || !r.starts_with(|c: char| c.is_ascii_alphabetic()) {
            unit_m = Some(match u.as_str() {
                "毫米" | "mm" => 0.001,
                "厘米" | "cm" => 0.01,
                "英尺" | "ft" | "feet" | "foot" => 0.3048,
                x if x.starts_with("millimet") => 0.001,
                x if x.starts_with("centimet") => 0.01,
                _ => 1.,
            });
            tail = r;
        }
    }
    Some((Quantity { value, unit_m }, tail))
}
fn label(s: &str) -> Option<(usize, &str)> {
    let m = rx!(
        r"^(width\b|depth\b|height\b|宽度?|进深|深度?|高度?|长度?)\s*(?:(?:is\b|为|是)\s*)?[:=]?\s*"
    )
    .captures(s)?;
    let i = match m.get(1)?.as_str() {
        "width" | "宽" | "宽度" => 0,
        "height" | "高" | "高度" => 2,
        _ => 1,
    };
    Some((i, &s[m.get(0)?.end()..]))
}
fn result(d: [Option<f64>; 3]) -> SimpleBoxRecognition {
    match d {
        [Some(width_m), Some(depth_m), Some(height_m)] => Dimensions {
            width_m,
            depth_m,
            height_m,
        },
        _ => ClarifyDimensions,
    }
}
fn sep(s: &str) -> Option<&str> {
    let s = s.trim_start();
    match s.chars().next()? {
        c @ ('x' | '×' | '*') => Some(s[c.len_utf8()..].trim_start()),
        _ => None,
    }
}
pub fn recognize_simple_box(input: &str) -> SimpleBoxRecognition {
    if input.len() > 4096 || input.chars().any(|c| c.is_control() && c != '\t') {
        return NotBox;
    }
    let n = normalize_width(input);
    let s = n
        .trim()
        .trim_end_matches(['。', '.', '!', '?', '！', '？'])
        .trim_end();
    let p=rx!(r"^(?:please\s+)?(?:(?:create|draw|make|model|build)\s+)?(?:(?:a|one|single)\s+)?(?:(?:single|simple)\s+)*(?:rectangular prism|cuboid|box)\b").find(s)
 .or_else(||rx!(r"^(?:请\s*)?(?:(?:创建|画|绘制|建模|建|做)\s*)?(?:一个|单个|一只)?\s*(?:简单的?)?\s*(?:长方体|盒子|方盒)").find(s));
    let Some(p) = p else { return NotBox };
    let mut s = trim_join(&s[p.end()..]);
    if let Some(m) = rx!(r"^(?:with dimensions\b|with\b|尺寸(?:为|是)?|的)").find(s) {
        s = trim_join(&s[m.end()..]);
    }
    if s.is_empty() {
        return ClarifyDimensions;
    }
    if label(s).is_some() {
        let mut d = [None; 3];
        let mut seen = [false; 3];
        let mut dup = false;
        while !s.is_empty() {
            let Some((i, r)) = label(s) else {
                return UnsupportedCompound;
            };
            if r.is_empty() {
                return ClarifyDimensions;
            }
            let Some((q, r)) = quantity(r) else {
                return UnsupportedCompound;
            };
            dup |= seen[i];
            seen[i] = true;
            d[i] = q.metres(None);
            s = trim_join(r);
            if let Some(m) = rx!(r"^(?:and\b|和)\s*").find(s) {
                s = &s[m.end()..];
                if s.is_empty() {
                    return UnsupportedCompound;
                }
            }
        }
        return if dup { ClarifyDimensions } else { result(d) };
    }
    let Some((a, r)) = quantity(s) else {
        return UnsupportedCompound;
    };
    let Some(r) = sep(r) else {
        return if r.trim().is_empty() {
            ClarifyDimensions
        } else {
            UnsupportedCompound
        };
    };
    if r.is_empty() {
        return ClarifyDimensions;
    }
    let Some((b, r)) = quantity(r) else {
        return UnsupportedCompound;
    };
    let Some(r) = sep(r) else {
        return if r.trim().is_empty() {
            ClarifyDimensions
        } else {
            UnsupportedCompound
        };
    };
    if r.is_empty() {
        return ClarifyDimensions;
    }
    let Some((c, r)) = quantity(r) else {
        return UnsupportedCompound;
    };
    if !r.trim().is_empty() {
        return UnsupportedCompound;
    }
    let shared = if a.unit_m.is_none() && b.unit_m.is_none() {
        c.unit_m
    } else {
        None
    };
    result([a.metres(shared), b.metres(shared), c.metres(None)])
}
#[cfg(test)]
mod tests {
    use super::*;
    const BOX: SimpleBoxRecognition = Dimensions {
        width_m: 4.,
        depth_m: 2.,
        height_m: 3.,
    };
    #[test]
    fn full_english_chinese_and_triplet() {
        for s in [
            "请做一个长方体，宽4000毫米，进深200厘米，高3米。",
            "Please build a cuboid with dimensions height 3 m, width 4 m and depth 2m",
            "box ４×２×３m",
            "box 4mx2mx3m",
            "box 4000 mm * 200 cm * 3 m",
        ] {
            assert_eq!(recognize_simple_box(s), BOX, "{s}");
        }
    }
    #[test]
    fn missing_and_invalid_units_are_not_guessed() {
        for s in [
            "做一个长方体",
            "box width 4m depth 2m",
            "box 4x2x3",
            "box 4m x 2 x 3m",
            "box 4x2x0m",
            "box 4x2x-3m",
            "box 4x2x1e999m",
            "box width 4m width 5m depth 2m height 3m",
        ] {
            assert_eq!(recognize_simple_box(s), ClarifyDimensions, "{s}");
        }
    }
    #[test]
    fn compound_and_negative_are_not_partial() {
        for s in [
            "box 4x2x3m then cut a hole",
            "box width 4m depth 2m height 3m and move it",
            "box 4x2x3m; export STEP",
            "长方体宽4米，进深2米，高3米和窗洞",
            "box 4 m x 2 m x 3 miles",
            "box 4x2x3x9m",
        ] {
            assert_eq!(recognize_simple_box(s), UnsupportedCompound, "{s}");
        }
        for s in [
            "make two boxes",
            "don't create a box 4x2x3m",
            "simulate Box Width=4 Depth=2 Height=3",
            "optimize my building",
        ] {
            assert_eq!(recognize_simple_box(s), NotBox, "{s}");
        }
    }
}
