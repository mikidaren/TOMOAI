use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
type P = [i128; 3];

/// Bounded serialized polygon; no duplicate closing point. Padding is private.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<[i64;2]>", into = "Vec<[i64;2]>")]
pub struct Outline {
    points: [[i64; 2]; 16],
    len: usize,
}
impl TryFrom<Vec<[i64; 2]>> for Outline {
    type Error = &'static str;
    fn try_from(v: Vec<[i64; 2]>) -> std::result::Result<Self, Self::Error> {
        if !(3..=16).contains(&v.len())
            || v.iter().flatten().any(|x| x.unsigned_abs() > 1_000_000_000)
        {
            return Err("profile polygon needs 3..16 bounded points");
        }
        let cross = |a: [i64; 2], b: [i64; 2], c: [i64; 2]| {
            (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128
                - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
        };
        let sign = cross(v[0], v[1], v[2]).signum();
        if sign == 0
            || (0..v.len()).any(|i| {
                (0..v.len()).any(|j| {
                    j != i
                        && j != (i + 1) % v.len()
                        && cross(v[i], v[(i + 1) % v.len()], v[j]).signum() != sign
                })
            })
        {
            return Err("profile polygon must be a strictly convex ordered boundary");
        }
        let mut points = [[0; 2]; 16];
        points[..v.len()].copy_from_slice(&v);
        Ok(Self {
            points,
            len: v.len(),
        })
    }
}
impl From<Outline> for Vec<[i64; 2]> {
    fn from(o: Outline) -> Self {
        o.slice().to_vec()
    }
}
impl Outline {
    pub fn slice(&self) -> &[[i64; 2]] {
        &self.points[..self.len]
    }
    pub fn twice_area(&self) -> i128 {
        let v = self.slice();
        (0..v.len())
            .map(|i| {
                let a = v[i];
                let b = v[(i + 1) % v.len()];
                a[0] as i128 * b[1] as i128 - a[1] as i128 * b[0] as i128
            })
            .sum::<i128>()
            .abs()
    }
}
pub fn axes(axis: usize) -> Result<[usize; 3]> {
    if axis > 2 {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "profile extrusion axis must be 0,1,2",
        ));
    }
    Ok([(axis + 1) % 3, (axis + 2) % 3, axis])
}
pub fn vertices(origin: [i64; 3], axis: usize, outline: Outline, depth: i64) -> Result<Vec<P>> {
    let [u, v, n] = axes(axis)?;
    if !(1..=1_000_000_000).contains(&depth) {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "positive profile depth required",
        ));
    }
    let mut out = Vec::new();
    for d in [0, depth] {
        for q in outline.slice() {
            let mut p = origin.map(i128::from);
            p[u] += q[0] as i128;
            p[v] += q[1] as i128;
            p[n] += d as i128;
            out.push(p);
        }
    }
    Ok(out)
}
pub fn bounds(v: &[P]) -> ([i128; 3], [i128; 3]) {
    (
        std::array::from_fn(|i| v.iter().map(|p| p[i]).min().unwrap()),
        std::array::from_fn(|i| v.iter().map(|p| p[i]).max().unwrap()),
    )
}
fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: P, b: P) -> P {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
fn dot(a: P, b: P) -> i128 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
// Ordered corresponding planar section rings. Include every rail and both
// rims: unlike a constant prism, a tapered solid's rails are not parallel.
fn directions(v: &[P]) -> (Vec<P>, Vec<P>) {
    let n = v.len() / 2;
    let mut edges = Vec::new();
    let mut normals = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let d = sub(v[j], v[i]);
        let rail = sub(v[n + i], v[i]);
        edges.extend([d, sub(v[n + j], v[n + i]), rail]);
        normals.push(cross(d, rail));
    }
    normals.push(cross(sub(v[1], v[0]), sub(v[2], v[1])));
    (edges, normals)
}
/// Positive axis-aligned rectangles on parallel XY planes, connected by
/// corresponding edges; the four side faces are planar, the solid convex.
pub fn rectangular_loft(
    origin: [i64; 3],
    bottom: [i64; 2],
    top_offset: [i64; 2],
    top: [i64; 2],
    height: i64,
) -> Result<Vec<P>> {
    if bottom
        .into_iter()
        .chain(top)
        .chain([height])
        .any(|n| !(1..=1_000_000_000).contains(&n))
        || top_offset.iter().any(|n| n.unsigned_abs() > 1_000_000_000)
    {
        return Err(Fault::new(ErrorCode::InvalidIntent,"rectangular loft needs two positive bounded rectangles, bounded top offset and positive height"));
    }
    let [x, y, z] = origin.map(i128::from);
    let [w, d] = bottom.map(i128::from);
    let [a, b] = top_offset.map(i128::from);
    let [tw, td] = top.map(i128::from);
    let h = height as i128;
    Ok(vec![
        [x, y, z],
        [x + w, y, z],
        [x + w, y + d, z],
        [x, y + d, z],
        [x + a, y + b, z + h],
        [x + a + tw, y + b, z + h],
        [x + a + tw, y + b + td, z + h],
        [x + a, y + b + td, z + h],
    ])
}
pub fn rect(lo: [i64; 3], hi: [i64; 3]) -> Vec<P> {
    let [x, y, z] = lo.map(i128::from);
    let [a, b, c] = hi.map(i128::from);
    vec![
        [x, y, z],
        [a, y, z],
        [a, b, z],
        [x, b, z],
        [x, y, c],
        [a, y, c],
        [a, b, c],
        [x, b, c],
    ]
}
/// Convex polyhedra SAT, exact integer projections including edge cross axes.
/// Touch at a face/edge/point is not positive-volume overlap.
pub fn overlap(a: &[P], b: &[P]) -> bool {
    let (ae, mut an) = directions(a);
    let (be, bn) = directions(b);
    an.extend(bn);
    for &x in &ae {
        for &y in &be {
            an.push(cross(x, y));
        }
    }
    !an.into_iter().filter(|d| *d != [0; 3]).any(|d| {
        let ar = a.iter().map(|p| dot(*p, d));
        let br = b.iter().map(|p| dot(*p, d));
        ar.clone().max().unwrap() <= br.clone().min().unwrap()
            || br.max().unwrap() <= ar.min().unwrap()
    })
}
