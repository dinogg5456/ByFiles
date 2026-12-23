//! Table reconstruction, from drawn rules or from aligned columns of text.
use super::doc::Rect;
use super::layout::{Seg, Word, list_marker, segments};

#[derive(Debug, Clone)]
pub struct GridCell {
    /// Text lines, top to bottom.
    pub lines: Vec<Seg>,
    pub colspan: u32,
    pub rowspan: u32,
}

/// Rows only hold the cells that start in them, like an HTML table.
#[derive(Debug, Clone)]
pub struct Grid {
    pub rect: Rect,
    pub rows: Vec<Vec<(usize, GridCell)>>,
    pub columns: usize,
}

impl Grid {
    /// Rectangular text matrix; merged cells leave blanks.
    pub fn matrix(&self) -> Vec<Vec<String>> {
        let to_text = |c: &GridCell| c.lines.iter().map(Seg::text).collect::<Vec<_>>().join("\n");
        self.rows
            .iter()
            .map(|row| {
                let mut out = vec![String::new(); self.columns];
                for (at, cell) in row {
                    out[*at] = to_text(cell);
                }
                out
            })
            .collect()
    }
}

const TOUCH: f32 = 3.0;

/// Joins collinear pieces. Input is (position, from, to).
fn merge_lines(mut v: Vec<(f32, f32, f32)>) -> Vec<(f32, f32, f32)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(f32, f32, f32)> = Vec::new();
    for l in v {
        let near =
            out.iter_mut().rev().take_while(|o| l.0 - o.0 <= 2.0).find(|o| l.1 <= o.2 + TOUCH && l.2 >= o.1 - TOUCH);
        match near {
            Some(o) => {
                o.1 = o.1.min(l.1);
                o.2 = o.2.max(l.2);
            }
            None => out.push(l),
        }
    }
    out
}

fn distinct(mut v: Vec<f32>) -> Vec<f32> {
    v.sort_by(f32::total_cmp);
    v.dedup_by(|b, a| *b - *a < TOUCH);
    v
}

/// Extracts the tables with visible borders. Returns them and the words left outside.
pub fn ruled_tables(rules: &[Rect], mut words: Vec<Word>) -> (Vec<Grid>, Vec<Word>) {
    let h = merge_lines(rules.iter().filter(|r| r.y0 == r.y1).map(|r| (r.y0, r.x0, r.x1)).collect());
    let v = merge_lines(rules.iter().filter(|r| r.x0 == r.x1).map(|r| (r.x0, r.y0, r.y1)).collect());
    let mut grids = Vec::new();
    if h.len() < 2 || v.len() < 2 || h.len() * v.len() > 4_000_000 {
        return (grids, words);
    }
    // Connected components of crossing rules: h are nodes 0.., v follow.
    let mut group: Vec<usize> = (0..h.len() + v.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for (i, a) in h.iter().enumerate() {
        for (j, b) in v.iter().enumerate() {
            let meet = b.0 >= a.1 - TOUCH && b.0 <= a.2 + TOUCH && a.0 >= b.1 - TOUCH && a.0 <= b.2 + TOUCH;
            if meet {
                let (x, y) = (root(&mut group, i), root(&mut group, h.len() + j));
                group[x] = y;
            }
        }
    }
    let roots: Vec<usize> = (0..group.len()).map(|i| root(&mut group, i)).collect();
    let mut kinds = roots.clone();
    kinds.sort_unstable();
    kinds.dedup();
    for k in kinds {
        let hs: Vec<_> = h.iter().enumerate().filter(|(i, _)| roots[*i] == k).map(|x| *x.1).collect();
        let vs: Vec<_> = v.iter().enumerate().filter(|(i, _)| roots[h.len() + *i] == k).map(|x| *x.1).collect();
        let ys = distinct(hs.iter().map(|l| l.0).collect());
        let xs = distinct(vs.iter().map(|l| l.0).collect());
        if xs.len() < 2 || ys.len() < 2 || (xs.len() - 1) * (ys.len() - 1) < 2 || xs.len() > 300 || ys.len() > 3000 {
            continue;
        }
        if let Some(g) = build_grid(&xs, &ys, &hs, &vs, &mut words) {
            grids.push(g);
        }
    }
    (grids, words)
}

type Line = (f32, f32, f32);

fn build_grid(xs: &[f32], ys: &[f32], hs: &[Line], vs: &[Line], words: &mut Vec<Word>) -> Option<Grid> {
    let (nc, nr) = (xs.len() - 1, ys.len() - 1);
    let covers =
        |ls: &[Line], pos: f32, at: f32| ls.iter().any(|l| (l.0 - pos).abs() < TOUCH && l.1 <= at && l.2 >= at);
    let wall = |r: usize, c: usize| covers(vs, xs[c], (ys[r] + ys[r + 1]) / 2.0);
    let floor = |r: usize, c: usize| covers(hs, ys[r], (xs[c] + xs[c + 1]) / 2.0);
    // owner[r][c] = cell where the merged area starts
    let mut owner = vec![vec![None::<(usize, usize)>; nc]; nr];
    let mut spans = Vec::new();
    for r in 0..nr {
        for c in 0..nc {
            if owner[r][c].is_some() {
                continue;
            }
            let mut c2 = c + 1;
            while c2 < nc && owner[r][c2].is_none() && !wall(r, c2) {
                c2 += 1;
            }
            let mut r2 = r + 1;
            while r2 < nr && (c..c2).all(|k| !floor(r2, k) && owner[r2][k].is_none()) {
                r2 += 1;
            }
            for row in &mut owner[r..r2] {
                row[c..c2].fill(Some((r, c)));
            }
            spans.push((r, c, r2 - r, c2 - c));
        }
    }
    let locate = |w: &Word| {
        let (x, y) = ((w.rect.x0 + w.rect.x1) / 2.0, w.baseline - 0.3 * w.size);
        let c = xs.windows(2).position(|p| x >= p[0] && x < p[1])?;
        let r = ys.windows(2).position(|p| y >= p[0] && y < p[1])?;
        owner[r][c]
    };
    let mut content: std::collections::BTreeMap<(usize, usize), Vec<Word>> = Default::default();
    for w in words.iter() {
        if let Some(o) = locate(w) {
            content.entry(o).or_default().push(w.clone());
        }
    }
    // A lone frame around text or a chart grid is not a table.
    if content.len() < 2 {
        return None;
    }
    words.retain(|w| locate(w).is_none());
    let mut rows: Vec<Vec<(usize, GridCell)>> = vec![Vec::new(); nr];
    for (r, c, rs, cs) in spans {
        let lines = content.remove(&(r, c)).map(|w| segments(w, &[])).unwrap_or_default();
        rows[r].push((c, GridCell { lines, colspan: cs as u32, rowspan: rs as u32 }));
    }
    let rect = Rect { x0: xs[0], y0: ys[0], x1: xs[nc], y1: ys[nr] };
    Some(Grid { rect, rows, columns: nc })
}

/// Finds tables without borders: consecutive lines whose pieces fall into the same columns.
/// Returns them and the remaining lines, with the pieces of each line joined again.
pub fn aligned_tables(segs: Vec<Seg>) -> (Vec<Grid>, Vec<Seg>) {
    let mut rows: Vec<Vec<Seg>> = Vec::new();
    let mut sorted = segs;
    sorted.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    for s in sorted {
        match rows.last_mut() {
            Some(r) if (s.baseline - r[0].baseline).abs() <= 0.45 * s.size.max(r[0].size) => r.push(s),
            _ => rows.push(vec![s]),
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
        // A list marker set apart from its text is not a column.
        while r.len() > 1 && is_marker(&r[0]) {
            let first = r.remove(0);
            let words = first.words.into_iter().chain(std::mem::take(&mut r[0].words)).collect();
            r[0] = Seg::new(words);
        }
    }
    let mut grids = Vec::new();
    let mut lines = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let end = table_end(&rows, i);
        if end > i {
            grids.push(aligned_grid(&rows[i..end]));
            i = end;
        } else {
            let words = std::mem::take(&mut rows[i]).into_iter().flat_map(|s| s.words).collect();
            lines.push(Seg::new(words));
            i += 1;
        }
    }
    (grids, lines)
}

fn is_marker(s: &Seg) -> bool {
    let t = s.text();
    s.words.len() == 1 && t.chars().count() <= 4 && list_marker(&format!("{t} x")).is_some()
}

fn columns_of(rows: &[Vec<Seg>]) -> Vec<(f32, f32)> {
    let mut spans: Vec<(f32, f32)> =
        rows.iter().filter(|r| r.len() > 1).flatten().map(|s| (s.rect.x0, s.rect.x1)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(l) if s.0 < l.1 + 2.0 => l.1 = l.1.max(s.1),
            _ => out.push(s),
        }
    }
    out
}

/// No two pieces of a line share a column.
fn fits(rows: &[Vec<Seg>], cols: &[(f32, f32)]) -> bool {
    rows.iter().all(|r| {
        let at: Vec<Option<usize>> = r.iter().map(|s| column_at(s, cols)).collect();
        at.iter().all(Option::is_some) && at.windows(2).all(|w| w[0] != w[1])
    })
}

fn column_at(s: &Seg, cols: &[(f32, f32)]) -> Option<usize> {
    let mut hit = cols.iter().enumerate().filter(|(_, c)| s.rect.x0 < c.1 + 1.0 && s.rect.x1 > c.0 - 1.0);
    let first = hit.next()?.0;
    // Crossing several columns means it is a title, not a cell.
    hit.next().is_none().then_some(first)
}

fn table_end(rows: &[Vec<Seg>], from: usize) -> usize {
    if rows[from].len() < 2 {
        return from;
    }
    let mut end = from + 1;
    for next in from + 1..rows.len() {
        let gap = rows[next][0].baseline - rows[next - 1][0].baseline;
        if gap > 4.0 * rows[next][0].size {
            break;
        }
        let part = &rows[from..=next];
        let cols = columns_of(part);
        if cols.len() < 2 || !fits(part, &cols) {
            break;
        }
        if rows[next].len() > 1 {
            end = next + 1;
        }
    }
    let multi = rows[from..end].iter().filter(|r| r.len() > 1).count();
    if multi >= 2 { end } else { from }
}

fn aligned_grid(rows: &[Vec<Seg>]) -> Grid {
    let cols = columns_of(rows);
    let mut gaps: Vec<f32> = rows.windows(2).map(|w| w[1][0].baseline - w[0][0].baseline).collect();
    gaps.sort_by(f32::total_cmp);
    let usual = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
    let mut out: Vec<Vec<(usize, GridCell)>> = Vec::new();
    let mut rect = rows[0][0].rect;
    let mut last_y = f32::MIN;
    for r in rows {
        let y = r[0].baseline;
        let lone = (r.len() == 1).then(|| column_at(&r[0], &cols)).flatten().filter(|c| *c > 0);
        for s in r {
            rect = rect.union(&s.rect);
        }
        // A single piece hugging the line above is the rest of a wrapped cell.
        if let Some(c) = lone
            && y - last_y < 0.8 * usual
            && let Some((_, cell)) = out.last_mut().and_then(|p| p.iter_mut().find(|x| x.0 == c))
        {
            cell.lines.push(r[0].clone());
        } else {
            out.push(
                (0..cols.len())
                    .map(|c| {
                        let lines = r.iter().filter(|s| column_at(s, &cols) == Some(c)).cloned().collect();
                        (c, GridCell { lines, colspan: 1, rowspan: 1 })
                    })
                    .collect(),
            );
        }
        last_y = y;
    }
    Grid { rect, rows: out, columns: cols.len() }
}
