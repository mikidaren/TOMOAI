//! Simple polygon input and exact integer convex decomposition for material
//! proof only. Native authoring always extrudes the original normalized loop.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
pub const MAX_POINTS: usize = 256;
type Q = [i64; 2];
type P = [i128; 3];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<[i64;2]>", into = "Vec<[i64;2]>")]
pub struct SimpleOutline {
    points: [Q; MAX_POINTS],
    len: usize,
}
fn cross(a: Q, b: Q, c: Q) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}
fn on(a: Q, b: Q, p: Q) -> bool {
    cross(a, b, p) == 0 && (0..2).all(|k| a[k].min(b[k]) <= p[k] && p[k] <= a[k].max(b[k]))
}
fn intersects(a: Q, b: Q, c: Q, d: Q) -> bool {
    let [x, y, z, w] = [
        cross(a, b, c),
        cross(a, b, d),
        cross(c, d, a),
        cross(c, d, b),
    ];
    (x.signum() * y.signum() < 0 && z.signum() * w.signum() < 0)
        || on(a, b, c)
        || on(a, b, d)
        || on(c, d, a)
        || on(c, d, b)
}
fn area(v: &[Q]) -> i128 {
    (0..v.len())
        .map(|i| {
            let a = v[i];
            let b = v[(i + 1) % v.len()];
            a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128
        })
        .sum()
}
impl TryFrom<Vec<Q>> for SimpleOutline {
    type Error = &'static str;
    fn try_from(mut v: Vec<Q>) -> std::result::Result<Self, Self::Error> {
        if !(3..=MAX_POINTS).contains(&v.len())
            || v.iter().flatten().any(|q| q.unsigned_abs() > 1_000_000_000)
        {
            return Err("simple profile needs bounded 3..256 points");
        }
        let mut seen = std::collections::BTreeSet::new();
        if v.iter().any(|p| !seen.insert(*p)) {
            return Err("simple profile cannot repeat a vertex");
        }
        // Remove only exact collinear intermediate points, never an overlapping reversal.
        loop {
            let n = v.len();
            if let Some(i) = (0..n).find(|i| on(v[(i + n - 1) % n], v[(i + 1) % n], v[*i])) {
                v.remove(i);
                if v.len() < 3 {
                    return Err("collapsed simple profile");
                }
            } else {
                break;
            }
        }
        let n = v.len();
        if area(&v) == 0 || (0..n).any(|i| cross(v[(i + n - 1) % n], v[i], v[(i + 1) % n]) == 0) {
            return Err("collapsed or reversing simple profile edge");
        }
        for i in 0..n {
            for j in i + 1..n {
                if j == i + 1 || (i == 0 && j == n - 1) {
                    continue;
                }
                if intersects(v[i], v[(i + 1) % n], v[j], v[(j + 1) % n]) {
                    return Err("self-intersecting simple profile");
                }
            }
        }
        let mut points = [[0; 2]; MAX_POINTS];
        points[..n].copy_from_slice(&v);
        Ok(Self { points, len: n })
    }
}
impl From<SimpleOutline> for Vec<Q> {
    fn from(o: SimpleOutline) -> Self {
        o.slice().to_vec()
    }
}
impl SimpleOutline {
    pub fn slice(&self) -> &[Q] {
        &self.points[..self.len]
    }
    pub fn twice_area(&self) -> i128 {
        area(self.slice()).abs()
    }
    /// Deterministic exact ear clipping. Triangles are proof pieces only.
    pub fn triangles(&self) -> Result<Vec<[Q; 3]>> {
        let mut ring = self.slice().to_vec();
        if area(&ring) < 0 {
            ring.reverse()
        };
        let mut out = Vec::new();
        let total = self.twice_area();
        while ring.len() > 3 {
            let n = ring.len();
            // A true ear contains no other boundary vertex (including its diagonal).
            let i = (0..n)
                .find(|&i| {
                    let a = ring[(i + n - 1) % n];
                    let b = ring[i];
                    let c = ring[(i + 1) % n];
                    cross(a, b, c) > 0
                        && ring.iter().enumerate().all(|(j, p)| {
                            j == i
                                || j == (i + n - 1) % n
                                || j == (i + 1) % n
                                || !(cross(a, b, *p) >= 0
                                    && cross(b, c, *p) >= 0
                                    && cross(c, a, *p) >= 0)
                        })
                })
                .ok_or_else(|| {
                    Fault::new(
                        ErrorCode::InvalidIntent,
                        "simple profile decomposition failed",
                    )
                })?;
            out.push([ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]]);
            ring.remove(i);
        }
        if cross(ring[0], ring[1], ring[2]) <= 0 {
            return Err(Fault::new(
                ErrorCode::InvalidIntent,
                "degenerate simple profile decomposition",
            ));
        }
        out.push([ring[0], ring[1], ring[2]]);
        if out.iter().map(|t| cross(t[0], t[1], t[2])).sum::<i128>() != total {
            return Err(Fault::new(
                ErrorCode::InvalidIntent,
                "simple profile area proof mismatch",
            ));
        }
        Ok(out)
    }
}
pub fn vertices(origin: [i64; 3], axis: usize, outline: &[Q], depth: i64) -> Result<Vec<P>> {
    let [u, v, n] = crate::profile_prism::axes(axis)?;
    if !(1..=1_000_000_000).contains(&depth) {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "positive profile extrusion depth required",
        ));
    }
    let mut out = Vec::with_capacity(2 * outline.len());
    for d in [0, depth] {
        for q in outline {
            let mut p = origin.map(i128::from);
            p[u] += q[0] as i128;
            p[v] += q[1] as i128;
            p[n] += d as i128;
            out.push(p)
        }
    }
    Ok(out)
}
pub fn pieces(
    origin: [i64; 3],
    axis: usize,
    outline: SimpleOutline,
    depth: i64,
) -> Result<Vec<Vec<P>>> {
    outline
        .triangles()?
        .iter()
        .map(|q| vertices(origin, axis, q, depth))
        .collect()
}
pub fn positive_overlap(a: &[Vec<P>], b: &[Vec<P>]) -> bool {
    for x in a {
        let (lo, hi) = crate::profile_prism::bounds(x);
        for y in b {
            let (l, h) = crate::profile_prism::bounds(y);
            if (0..3).all(|k| lo[k].max(l[k]) < hi[k].min(h[k]))
                && crate::profile_prism::overlap(x, y)
            {
                return true;
            }
        }
    }
    false
}
