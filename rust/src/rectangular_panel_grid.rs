//! Integer-millimetre axis partition shared by exact framed panel families.
//! Remainders are distributed explicitly by one mm, never discarded.
use crate::types::{ErrorCode, Fault, Result};
pub(crate) type Interval = (i64, i64);
pub(crate) fn partition(
    length: i64,
    count: i64,
    bar: i64,
    border: bool,
    explicit: Option<&[i64]>,
    minimum_clear: i64,
) -> Result<(Vec<Interval>, Vec<Interval>)> {
    let bad = || {
        Fault::new(
            ErrorCode::InvalidIntent,
            "panel grid must leave positive clear spans and match the declared total",
        )
    };
    if length <= 0 || count <= 0 || bar <= 0 || minimum_clear <= 0 {
        return Err(bad());
    }
    let bars = if border {
        count.checked_add(1).ok_or_else(bad)?
    } else {
        count - 1
    };
    let clear = length
        .checked_sub(bars.checked_mul(bar).ok_or_else(bad)?)
        .ok_or_else(bad)?;
    if clear < count.checked_mul(minimum_clear).ok_or_else(bad)? {
        return Err(bad());
    }
    if let Some(c) = explicit {
        if c.len() as i64 != count
            || c.iter().any(|w| *w < minimum_clear)
            || c.iter().try_fold(0i64, |sum, w| sum.checked_add(*w)) != Some(clear)
        {
            return Err(bad());
        }
    }
    let mut cells = Vec::new();
    let mut webs = Vec::new();
    let mut pos = 0;
    if border {
        webs.push((pos, bar));
        pos += bar;
    }
    for i in 0..count {
        let width = explicit.map_or_else(
            || clear / count + i64::from(i < clear % count),
            |v| v[i as usize],
        );
        cells.push((pos, width));
        pos += width;
        if i < count - 1 || border {
            webs.push((pos, bar));
            pos += bar;
        }
    }
    debug_assert_eq!(pos, length);
    Ok((cells, webs))
}
