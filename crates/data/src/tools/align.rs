//! Which rows of two tables are the same one.
use byfiles_core::{JobCtx, Result};
use std::collections::HashMap;

/// Steps of a Myers search before it settles for the best path so far. Bounds time and memory.
const MAX_STEPS: usize = 500;
const WINDOW: usize = 200;
/// Two rows are the same one, edited, from this share of equal cells. Columns with few different
/// values, such as a country, count little.
const SIMILAR: f32 = 0.4;
/// The same for rows that are far apart.
const SIMILAR_FAR: f32 = 0.6;

/// Pairs of equal items in increasing order, like a text diff.
pub fn diff(a: &[u64], b: &[u64], ctx: &JobCtx) -> Result<Vec<(usize, usize)>> {
    let mut pairs = Vec::new();
    let mut work = vec![(0, a.len(), 0, b.len(), 0)];
    while let Some((mut a0, mut a1, mut b0, mut b1, depth)) = work.pop() {
        while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
            pairs.push((a0, b0));
            (a0, b0) = (a0 + 1, b0 + 1);
        }
        while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
            (a1, b1) = (a1 - 1, b1 - 1);
            pairs.push((a1, b1));
        }
        if a0 == a1 || b0 == b1 {
            continue;
        }
        ctx.check()?;
        let anchors = if depth < 40 { anchors(&a[a0..a1], &b[b0..b1]) } else { Vec::new() };
        if anchors.is_empty() {
            myers(&a[a0..a1], &b[b0..b1], ctx, |x, y| pairs.push((a0 + x, b0 + y)))?;
            continue;
        }
        let (mut a_from, mut b_from) = (a0, b0);
        for (x, y) in anchors {
            pairs.push((a0 + x, b0 + y));
            work.push((a_from, a0 + x, b_from, b0 + y, depth + 1));
            (a_from, b_from) = (a0 + x + 1, b0 + y + 1);
        }
        work.push((a_from, a1, b_from, b1, depth + 1));
    }
    pairs.sort_unstable();
    Ok(pairs)
}

/// Patience: items that appear once on each side, in the longest run that keeps the order.
fn anchors(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    const REPEATED: usize = usize::MAX;
    let mut in_a: HashMap<u64, usize> = HashMap::with_capacity(a.len());
    for (i, item) in a.iter().enumerate() {
        in_a.entry(*item).and_modify(|x| *x = REPEATED).or_insert(i);
    }
    let mut matches: HashMap<usize, usize> = HashMap::new();
    for (j, item) in b.iter().enumerate() {
        if let Some(&i) = in_a.get(item).filter(|i| **i != REPEATED) {
            matches.entry(i).and_modify(|y| *y = REPEATED).or_insert(j);
        }
    }
    let mut pairs: Vec<(usize, usize)> = matches.into_iter().filter(|(_, j)| *j != REPEATED).collect();
    pairs.sort_unstable();
    // Longest increasing run of the second member: `tails[n]` ends the best run of n + 1 pairs.
    let mut tails: Vec<usize> = Vec::new();
    let mut previous = vec![REPEATED; pairs.len()];
    for (p, (_, j)) in pairs.iter().enumerate() {
        let n = tails.partition_point(|t| pairs[*t].1 < *j);
        if n > 0 {
            previous[p] = tails[n - 1];
        }
        if n == tails.len() { tails.push(p) } else { tails[n] = p }
    }
    let mut run = Vec::with_capacity(tails.len());
    let mut at = tails.last().copied().unwrap_or(REPEATED);
    while at != REPEATED {
        run.push(pairs[at]);
        at = previous[at];
    }
    run.reverse();
    run
}

fn myers(a: &[u64], b: &[u64], ctx: &JobCtx, mut found: impl FnMut(usize, usize)) -> Result<()> {
    // What the other side does not have cannot match and only makes the search longer.
    let shared = |own: &[u64], other: &[u64]| -> Vec<usize> {
        let other: std::collections::HashSet<u64> = other.iter().copied().collect();
        (0..own.len()).filter(|i| other.contains(&own[*i])).collect()
    };
    let (left, right) = (shared(a, b), shared(b, a));
    let (n, m) = (left.len(), right.len());
    let same = |x: usize, y: usize| a[left[x]] == b[right[y]];
    let (mut x0, mut y0) = (0, 0);
    while x0 < n && y0 < m {
        ctx.check()?;
        // trace[d][i] is the furthest x on the diagonal 2 * i - d after d insertions and deletions.
        let mut trace: Vec<Vec<usize>> = Vec::new();
        let mut best = (0, 0, 0, 0);
        'search: for d in 0..=MAX_STEPS {
            let mut row = Vec::with_capacity(d + 1);
            for i in 0..=d {
                let k = 2 * i as isize - d as isize;
                let mut x = match trace.last() {
                    None => 0,
                    Some(before) if i == 0 || (i != d && before[i - 1] < before[i]) => before[i],
                    Some(before) => before[i - 1] + 1,
                };
                let mut y = (x as isize - k) as usize;
                while x0 + x < n && y0 + y < m && same(x0 + x, y0 + y) {
                    (x, y) = (x + 1, y + 1);
                }
                row.push(x);
                if x0 + x <= n && y0 + y <= m && x + y >= best.0 {
                    best = (x + y, d, i, x);
                }
                if x0 + x >= n && y0 + y >= m {
                    best = (x + y, d, i, x);
                    trace.push(row);
                    break 'search;
                }
            }
            trace.push(row);
        }
        let (length, mut d, mut i, mut x) = best;
        let advanced = (x, length - x);
        loop {
            let k = 2 * i as isize - d as isize;
            let start = if d == 0 {
                0
            } else {
                let before = &trace[d - 1];
                if i == 0 || (i != d && before[i - 1] < before[i]) { before[i] } else { before[i - 1] + 1 }
            };
            for x in start..x {
                found(left[x0 + x], right[(y0 as isize + x as isize - k) as usize]);
            }
            if d == 0 {
                break;
            }
            let before = &trace[d - 1];
            if i == 0 || (i != d && before[i - 1] < before[i]) {
                x = before[i];
            } else {
                i -= 1;
                x = before[i];
            }
            d -= 1;
        }
        (x0, y0) = (x0 + advanced.0, y0 + advanced.1);
    }
    Ok(())
}

/// Hashes of the cells that both tables have, row by row.
pub struct Grid {
    pub cells: Vec<u64>,
    pub width: usize,
}

impl Grid {
    pub fn row(&self, i: usize) -> &[u64] {
        &self.cells[i * self.width..(i + 1) * self.width]
    }

    pub fn len(&self) -> usize {
        self.cells.len().checked_div(self.width).unwrap_or(0)
    }
}

/// Hash of an empty cell.
pub const EMPTY: u64 = 0;

/// Pairs the rows `left` of `a` with the rows `right` of `b` by content; the rest stay alone.
pub fn by_content(a: &Grid, b: &Grid, left: &[usize], right: &[usize], ctx: &JobCtx) -> Result<Vec<(usize, usize)>> {
    if a.width == 0 {
        return Ok(Vec::new());
    }
    let whole = |grid: &Grid, rows: &[usize]| -> Vec<u64> { rows.iter().map(|i| mix(grid.row(*i))).collect() };
    let (hash_a, hash_b) = (whole(a, left), whole(b, right));
    let equal = diff(&hash_a, &hash_b, ctx)?;
    let mut pairs: Vec<(usize, usize)> = equal.iter().map(|(x, y)| (left[*x], right[*y])).collect();
    let (mut free_a, mut free_b) = (vec![true; left.len()], vec![true; right.len()]);
    for (x, y) in &equal {
        (free_a[*x], free_b[*y]) = (false, false);
    }
    // A row that only moved is not a difference.
    let mut moved: HashMap<u64, Vec<usize>> = HashMap::new();
    for y in (0..right.len()).rev().filter(|y| free_b[*y]) {
        moved.entry(hash_b[y]).or_default().push(y);
    }
    for x in 0..left.len() {
        if free_a[x]
            && let Some(y) = moved.get_mut(&hash_a[x]).and_then(Vec::pop)
        {
            (free_a[x], free_b[y]) = (false, false);
            pairs.push((left[x], right[y]));
        }
    }
    if !free_a.contains(&true) || !free_b.contains(&true) {
        return Ok(pairs);
    }

    let weights = weights(a, b);
    let similar = |x: usize, y: usize| similarity(a.row(left[x]), b.row(right[y]), &weights);
    // Same number, name or code, and little else changed.
    let mut order: Vec<usize> = (0..a.width).filter(|c| weights[*c] > 0.5).collect();
    order.sort_by(|x, y| weights[*y].total_cmp(&weights[*x]));
    for column in order {
        ctx.check()?;
        let once = |grid: &Grid, rows: &[usize], free: &[bool]| {
            let mut seen: HashMap<u64, Option<usize>> = HashMap::new();
            for i in (0..rows.len()).filter(|i| free[*i]) {
                let value = grid.row(rows[i])[column];
                if value != EMPTY {
                    seen.entry(value).and_modify(|x| *x = None).or_insert(Some(i));
                }
            }
            seen
        };
        let (in_a, in_b) = (once(a, left, &free_a), once(b, right, &free_b));
        for (value, x) in in_a {
            if let (Some(x), Some(Some(y))) = (x, in_b.get(&value))
                && similar(x, *y) >= SIMILAR_FAR
            {
                (free_a[x], free_b[*y]) = (false, false);
                pairs.push((left[x], right[*y]));
            }
        }
    }

    // What is left between two equal rows, in order.
    let rest = |free: &[bool], from: usize, to: usize| (from..to).filter(|i| free[*i]).collect::<Vec<_>>();
    let gap_cells: usize = free_a.iter().filter(|f| **f).count() * a.width;
    let window = if gap_cells > 200_000 { WINDOW / 8 } else { WINDOW };
    let (mut from_a, mut from_b) = (0, 0);
    for (x, y) in equal.into_iter().chain([(left.len(), right.len())]) {
        if x > from_a && y > from_b {
            let (one, other) = (rest(&free_a, from_a, x), rest(&free_b, from_b, y));
            near(&one, &other, window, &similar, ctx, |x, y| pairs.push((left[x], right[y])))?;
        }
        (from_a, from_b) = (x + 1, y + 1);
    }
    Ok(pairs)
}

/// Pairs similar rows keeping the order, a window at a time so that a long gap stays linear.
fn near(
    a: &[usize],
    b: &[usize],
    window: usize,
    similar: &impl Fn(usize, usize) -> f32,
    ctx: &JobCtx,
    mut found: impl FnMut(usize, usize),
) -> Result<()> {
    let (mut a0, mut b0) = (0, 0);
    while a0 < a.len() && b0 < b.len() {
        ctx.check()?;
        let (n, m) = ((a.len() - a0).min(window), (b.len() - b0).min(window));
        let mut table = vec![0f32; (n + 1) * (m + 1)];
        let mut scores = vec![0f32; n * m];
        let at = |x: usize, y: usize| x * (m + 1) + y;
        for x in (0..n).rev() {
            for y in (0..m).rev() {
                let score = similar(a[a0 + x], b[b0 + y]);
                let paired = if score >= SIMILAR { score + table[at(x + 1, y + 1)] } else { 0.0 };
                scores[x * m + y] = score;
                table[at(x, y)] = paired.max(table[at(x + 1, y)]).max(table[at(x, y + 1)]);
            }
        }
        let (mut x, mut y) = (0, 0);
        let mut last = None;
        while x < n && y < m {
            let score = scores[x * m + y];
            if score >= SIMILAR && table[at(x, y)] == score + table[at(x + 1, y + 1)] {
                found(a[a0 + x], b[b0 + y]);
                last = Some((x, y));
                (x, y) = (x + 1, y + 1);
            } else if table[at(x + 1, y)] >= table[at(x, y + 1)] {
                x += 1;
            } else {
                y += 1;
            }
        }
        // The rows after the last pair may match with the next window.
        let (dx, dy) = last.map_or((n, m), |(x, y)| (x + 1, y + 1));
        // Half a window at least, or thousands of rows with a pair each would take forever.
        let (dx, dy) = if dx * 2 < n && dy * 2 < m { (n.div_ceil(2), m.div_ceil(2)) } else { (dx, dy) };
        (a0, b0) = (a0 + dx, b0 + dy);
    }
    Ok(())
}

fn mix(cells: &[u64]) -> u64 {
    cells.iter().fold(0x9E37_79B9_7F4A_7C15, |h: u64, c| (h.rotate_left(23) ^ c).wrapping_mul(0xD6E8_FEB8_6659_FD93))
}

/// How much each column tells one row from another, from a sample.
fn weights(a: &Grid, b: &Grid) -> Vec<f32> {
    let sample = |column: usize| {
        let share = |grid: &Grid| {
            let step = grid.len() / 1000 + 1;
            let values = (0..grid.len()).step_by(step).map(|i| grid.row(i)[column]).filter(|v| *v != EMPTY);
            let (mut total, mut different) = (0, std::collections::HashSet::new());
            values.for_each(|v| {
                total += 1;
                different.insert(v);
            });
            different.len() as f32 / total.max(1) as f32
        };
        0.1 + 0.9 * share(a).max(share(b))
    };
    (0..a.width).map(sample).collect()
}

fn similarity(a: &[u64], b: &[u64], weights: &[f32]) -> f32 {
    let (mut equal, mut total) = (0.0, 0.0);
    for i in 0..a.len() {
        if a[i] != EMPTY || b[i] != EMPTY {
            total += weights[i];
            if a[i] == b[i] {
                equal += weights[i];
            }
        }
    }
    if total > 0.0 { equal / total } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcs(a: &[u64], b: &[u64]) -> usize {
        let mut row = vec![0; b.len() + 1];
        for x in a {
            let mut corner = 0;
            for (j, y) in b.iter().enumerate() {
                let up = row[j + 1];
                row[j + 1] = if x == y { corner + 1 } else { up.max(row[j]) };
                corner = up;
            }
        }
        row[b.len()]
    }

    fn check(a: &[u64], b: &[u64], pairs: &[(usize, usize)]) {
        assert!(pairs.iter().all(|(x, y)| a[*x] == b[*y]));
        assert!(pairs.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "{pairs:?}");
    }

    #[test]
    fn myers_finds_the_longest_common_run() {
        let mut seed = 7u64;
        let mut random = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..300 {
            let (n, m, values) = (random(30), random(30), random(5) + 1);
            let a: Vec<u64> = (0..n).map(|_| random(values)).collect();
            let b: Vec<u64> = (0..m).map(|_| random(values)).collect();
            let mut pairs = Vec::new();
            myers(&a, &b, &JobCtx::silent(), |x, y| pairs.push((x, y))).unwrap();
            pairs.sort_unstable();
            check(&a, &b, &pairs);
            assert_eq!(pairs.len(), lcs(&a, &b), "{a:?} {b:?}");
            check(&a, &b, &diff(&a, &b, &JobCtx::silent()).unwrap());
        }
    }

    #[test]
    fn long_and_repetitive_input_stays_bounded() {
        let a: Vec<u64> = (0..60_000).map(|i| i * i % 7).collect();
        let b: Vec<u64> = (0..60_000).map(|i| i * i % 11 % 7).collect();
        let start = std::time::Instant::now();
        let pairs = diff(&a, &b, &JobCtx::silent()).unwrap();
        check(&a, &b, &pairs);
        assert!(pairs.len() > 10_000);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
