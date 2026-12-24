//! Strict natural reply parser for one outstanding CAD concept-height question.
//! A parsed reply is data, not approval, geometry, or a host command.
use crate::{
    architectural_reference_box::{AssumedHeight, HeightBasis},
    types::{ErrorCode, Fault, Result},
};
const MAX_REPLY_BYTES: usize = 256;
const MAX_HEIGHT_MM: u64 = 1_000_000_000;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadHeightReply {
    ConceptHeight(AssumedHeight),
    OutlineOnly,
}
fn invalid() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "请只回答一个明确的概念高度（例如 3 米或 3000 毫米），或说只保留轮廓。",
    )
}
fn limit() -> Fault {
    Fault::new(ErrorCode::LimitExceeded, "概念高度或回复长度超出范围。")
}
pub(crate) fn exact_mm(number: &str, places: u32) -> Result<u64> {
    let (integer, frac) = match number.split_once('.') {
        Some((integer, frac)) if !frac.is_empty() && (frac.bytes().all(|b| b.is_ascii_digit())) => {
            (integer, frac)
        }
        Some(_) => return Err(invalid()),
        None => (number, ""),
    };
    if integer.is_empty() || !integer.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let frac = frac.trim_end_matches('0');
    if frac.len() > places as usize {
        return Err(invalid());
    }
    let integer = integer.parse::<u64>().map_err(|_| limit())?;
    let sub = if frac.is_empty() {
        0
    } else {
        frac.parse::<u64>().map_err(|_| invalid())? * 10_u64.pow(places - frac.len() as u32)
    };
    let mm = integer
        .checked_mul(10_u64.pow(places))
        .and_then(|i| i.checked_add(sub))
        .ok_or_else(limit)?;
    if mm == 0 {
        return Err(invalid());
    }
    if mm > MAX_HEIGHT_MM {
        return Err(limit());
    }
    Ok(mm)
}
/// Full bounded input, no implicit units, rounding or extra instructions.
pub fn parse_cad_height_reply(raw: &str) -> Result<CadHeightReply> {
    if raw.len() > MAX_REPLY_BYTES {
        return Err(limit());
    }
    if raw.chars().any(char::is_control) {
        return Err(invalid());
    }
    let text = raw.trim();
    let text = text.strip_suffix('。').unwrap_or(text).trim();
    if matches!(text, "只保留轮廓" | "仅保留轮廓" | "先只保留轮廓")
        || text.eq_ignore_ascii_case("outline only")
    {
        return Ok(CadHeightReply::OutlineOnly);
    }
    let quantity = if let Some(rest) = text.strip_prefix('用') {
        rest.strip_suffix("做概念体量").ok_or_else(invalid)?.trim()
    } else {
        text
    };
    let number_end = quantity
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(quantity.len());
    let (number, unit) = quantity.split_at(number_end);
    let unit = unit.trim();
    let places = if matches!(unit, "毫米") || unit.eq_ignore_ascii_case("mm") {
        0
    } else if matches!(unit, "米") || unit.eq_ignore_ascii_case("m") {
        3
    } else {
        return Err(invalid());
    };
    Ok(CadHeightReply::ConceptHeight(AssumedHeight {
        height_mm: exact_mm(number, places)?,
        basis: HeightBasis::UserExplicitConceptual,
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn mm(n: u64) -> CadHeightReply {
        CadHeightReply::ConceptHeight(AssumedHeight {
            height_mm: n,
            basis: HeightBasis::UserExplicitConceptual,
        })
    }
    #[test]
    fn exact_whole_replies_and_equivalent_units() {
        for (s, n) in [
            ("3米", 3000),
            ("3000 毫米", 3000),
            ("用2.5米做概念体量", 2500),
            ("2.5m", 2500),
            ("0.001 米", 1),
            ("1.234000 M", 1234),
            ("3000.000mm", 3000),
            (" 3 米。 ", 3000),
            ("1000000米", MAX_HEIGHT_MM),
        ] {
            assert_eq!(parse_cad_height_reply(s).unwrap(), mm(n), "{s}");
        }
    }
    #[test]
    fn only_explicit_outline_only_is_a_reply() {
        for s in ["只保留轮廓", "仅保留轮廓。", "先只保留轮廓", "outline only"] {
            assert_eq!(
                parse_cad_height_reply(s).unwrap(),
                CadHeightReply::OutlineOnly
            );
        }
    }
    #[test]
    fn no_rounding_defaults_or_consent() {
        for s in [
            "",
            "3",
            "三米",
            "0米",
            "0.0001米",
            "3000.1毫米",
            "2..5米",
            "2.米",
            ".5米",
            "-3米",
            "+3米",
            "3e0m",
            "3cm",
            "3米、4米",
            "用2.5米直接提交",
            "用3米做概念体量并提交",
            "3米，确认写入整个工程",
            "只保留轮廓并导出",
            "好的",
            "确认",
            "3米\n提交",
            "3米 是实际楼层高度",
        ] {
            assert!(parse_cad_height_reply(s).is_err(), "accepted {s:?}");
        }
    }
    #[test]
    fn token_and_numeric_budgets() {
        for s in [
            "1000000001毫米".to_string(),
            "18446744073709551615米".into(),
            format!("{}米", "1".repeat(MAX_REPLY_BYTES)),
        ] {
            assert_eq!(
                parse_cad_height_reply(&s).unwrap_err().code,
                ErrorCode::LimitExceeded
            );
        }
    }
}
