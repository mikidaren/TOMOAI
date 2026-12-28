//! Exact integer nominal orthogonal footprint partition. Coordinates are from the
//! pinned source contour; cells cover the polygon, never its enclosing box.
pub(super) type Rect = [[i64; 2]; 2];

pub(super) fn partition(mut ring: Vec<[i64; 2]>) -> Option<Vec<Rect>> {
    if ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 4 {
        return None;
    }
    let n = ring.len();
    let edges = ring
        .iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
        .take(n)
        .collect::<Vec<_>>();
    if edges.iter().any(|(a, b)| (a[0] == b[0]) == (a[1] == b[1])) {
        return None;
    }
    // Nonadjacent contact/retracing is not a simple source ring.
    for i in 0..n {
        let (a, b) = edges[i];
        for j in i + 1..n {
            let (c, d) = edges[j];
            let adjacent = j == i + 1 || i == 0 && j == n - 1;
            let low: [i64; 2] = std::array::from_fn(|k| a[k].min(b[k]).max(c[k].min(d[k])));
            let high: [i64; 2] = std::array::from_fn(|k| a[k].max(b[k]).min(c[k].max(d[k])));
            let contact = (0..2).all(|k| low[k] <= high[k]);
            if contact && (!adjacent || low != high) {
                return None;
            }
        }
    }
    let mut xs = ring.iter().map(|p| p[0]).collect::<Vec<_>>();
    xs.sort_unstable();
    xs.dedup();
    let mut cells: Vec<Rect> = Vec::new();
    for x in xs.windows(2) {
        let mut ys = edges
            .iter()
            .filter_map(|(a, b)| {
                (a[1] == b[1] && a[0].min(b[0]) <= x[0] && a[0].max(b[0]) >= x[1]).then_some(a[1])
            })
            .collect::<Vec<_>>();
        ys.sort_unstable();
        if ys.len() % 2 != 0 {
            return None;
        }
        for y in ys.chunks_exact(2) {
            if y[0] >= y[1] {
                return None;
            }
            if let Some(prev) = cells
                .iter_mut()
                .find(|r| r[1][0] == x[0] && r[0][1] == y[0] && r[1][1] == y[1])
            {
                prev[1][0] = x[1];
            } else {
                cells.push([[x[0], y[0]], [x[1], y[1]]]);
            }
        }
    }
    let area2 = edges
        .iter()
        .map(|(a, b)| i128::from(a[0]) * i128::from(b[1]) - i128::from(b[0]) * i128::from(a[1]))
        .sum::<i128>()
        .abs();
    let twice = 2 * cells
        .iter()
        .map(|r| i128::from(r[1][0] - r[0][0]) * i128::from(r[1][1] - r[0][1]))
        .sum::<i128>();
    (twice == area2 && twice > 0).then_some(cells)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concave_source_outline_excludes_empty_notch() {
        let p = vec![
            [0, 0],
            [400, 0],
            [400, 100],
            [100, 100],
            [100, 500],
            [0, 500],
        ];
        let r = partition(p.clone()).unwrap();
        assert_eq!(r, vec![[[0, 0], [100, 500]], [[100, 0], [400, 100]]]);
        assert_eq!(partition(p.into_iter().rev().collect()).unwrap(), r);
        assert!(partition(vec![
            [0, 0],
            [400, 0],
            [400, 400],
            [100, 400],
            [100, -100],
            [0, -100]
        ])
        .is_none());
    }
}
