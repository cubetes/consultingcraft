//! `OneDSolve`: collision-free 1D label stacker with automatic leader lines and manual drag
//! offset / snap-back support.

use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

pub const SNAP_BACK_RADIUS_PT: f64 = 10.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ManualLabelOffset {
    pub dx_pt: f64,
    pub dy_pt: f64,
}

impl ManualLabelOffset {
    pub fn normalized(self) -> Option<Self> {
        if self.dx_pt.hypot(self.dy_pt) <= SNAP_BACK_RADIUS_PT {
            None
        } else {
            Some(self)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OneDLabelItem {
    pub id: String,
    pub desired_center: f64,
    pub size: f64,
    /// Optional owning segment interval `[seg_min, seg_max]` along the solved axis.
    pub seg_min: f64,
    pub seg_max: f64,
    /// Anchor coordinate along the solved axis (typically segment center).
    pub anchor: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OneDPlacedLabel {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub center: f64,
    pub displacement: f64,
    pub needs_leader: bool,
}

/// Solves non-overlapping 1D label positions along a single axis (vertical for columns, horizontal
/// for bars).
///
/// Guarantees that in sorted output order:
/// `placed[i].start >= placed[i - 1].end + min_gap - 1e-6`.
pub fn one_d_solve(
    items: &[OneDLabelItem],
    min_gap: f64,
    leader_threshold_pt: f64,
    bounds: Option<(f64, f64)>,
) -> Vec<OneDPlacedLabel> {
    if items.is_empty() {
        return Vec::new();
    }
    let gap = min_gap.max(0.0);

    // Sort by desired center (stable by original index).
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| {
        let d = items[a].desired_center - items[b].desired_center;
        if d.abs() > 1e-9 {
            d.total_cmp(&0.0)
        } else {
            a.cmp(&b)
        }
    });

    // Partition into contiguous colliding blocks and center each block around the mean desired
    // position (isotonic / pool-adjacent-violators style) so tight stacks stay balanced.
    struct Block {
        indices: Vec<usize>,
        total_size: f64,
        sum_desired: f64,
    }
    impl Block {
        fn start(&self, gap: f64) -> f64 {
            let span = self.total_size + gap * (self.indices.len().saturating_sub(1)) as f64;
            let mean = self.sum_desired / self.indices.len() as f64;
            mean - span * 0.5
        }
        fn end(&self, gap: f64) -> f64 {
            let span = self.total_size + gap * (self.indices.len().saturating_sub(1)) as f64;
            let mean = self.sum_desired / self.indices.len() as f64;
            mean + span * 0.5
        }
    }

    let mut blocks: Vec<Block> = Vec::with_capacity(order.len());
    for idx in order {
        let item = &items[idx];
        blocks.push(Block {
            indices: vec![idx],
            total_size: item.size.max(0.0),
            sum_desired: item.desired_center,
        });
        while blocks.len() >= 2 {
            let last_i = blocks.len() - 1;
            let prev_end = blocks[last_i - 1].end(gap);
            let cur_start = blocks[last_i].start(gap);
            if cur_start < prev_end + gap - 1e-9 {
                let last = blocks.pop().unwrap();
                let prev = blocks.last_mut().unwrap();
                prev.indices.extend(last.indices);
                prev.total_size += last.total_size;
                prev.sum_desired += last.sum_desired;
            } else {
                break;
            }
        }
    }

    // Emit initial positions from balanced blocks.
    let mut placed_by_order: Vec<(usize, f64, f64)> = Vec::with_capacity(items.len());
    for b in &blocks {
        let mut cur = b.start(gap);
        for &idx in &b.indices {
            let sz = items[idx].size.max(0.0);
            placed_by_order.push((idx, cur, cur + sz));
            cur += sz + gap;
        }
    }

    // Optional bounds clamp + strict forward/backward repair guaranteeing zero overlap.
    if let Some((min_b, max_b)) = bounds {
        if let Some(first) = placed_by_order.first() {
            if first.1 < min_b {
                let shift = min_b - first.1;
                for p in &mut placed_by_order {
                    p.1 += shift;
                    p.2 += shift;
                }
            }
        }
        // Forward enforce gap.
        for i in 1..placed_by_order.len() {
            let req = placed_by_order[i - 1].2 + gap;
            if placed_by_order[i].1 < req {
                let shift = req - placed_by_order[i].1;
                placed_by_order[i].1 += shift;
                placed_by_order[i].2 += shift;
            }
        }
        // If overflowing max bound, push back as far as feasible without crossing min_b.
        if let Some(last) = placed_by_order.last() {
            if last.2 > max_b {
                let overflow = last.2 - max_b;
                let total_span = placed_by_order
                    .iter()
                    .map(|p| p.2 - p.1)
                    .sum::<f64>()
                    + gap * (placed_by_order.len().saturating_sub(1)) as f64;
                if total_span <= (max_b - min_b) + 1e-6 {
                    // Only the last one moves back; it pushes the others as far as they are in its way.
                    if let Some(last) = placed_by_order.last_mut() {
                        last.1 -= overflow;
                        last.2 -= overflow;
                    }
                    for i in (0..placed_by_order.len().saturating_sub(1)).rev() {
                        let limit = placed_by_order[i + 1].1 - gap;
                        if placed_by_order[i].2 > limit {
                            let shift = placed_by_order[i].2 - limit;
                            placed_by_order[i].1 -= shift;
                            placed_by_order[i].2 -= shift;
                        }
                    }
                } else {
                    // Dense stack exceeds bounds: start cleanly at min_b and preserve zero overlap.
                    let mut cur = min_b;
                    for p in &mut placed_by_order {
                        let sz = p.2 - p.1;
                        p.1 = cur;
                        p.2 = cur + sz;
                        cur += sz + gap;
                    }
                }
            }
        }
    }

    // Final invariant sweep (strict zero-overlap guarantee).
    for i in 1..placed_by_order.len() {
        let req = placed_by_order[i - 1].2 + gap;
        if placed_by_order[i].1 < req {
            let shift = req - placed_by_order[i].1;
            placed_by_order[i].1 += shift;
            placed_by_order[i].2 += shift;
        }
    }

    placed_by_order
        .into_iter()
        .map(|(idx, start, end)| {
            let item = &items[idx];
            let center = (start + end) * 0.5;
            let displacement = center - item.anchor;
            let outside_seg = center < item.seg_min || center > item.seg_max || (item.seg_max - item.seg_min) < item.size * 0.85;
            let needs_leader = outside_seg && displacement.abs() > leader_threshold_pt;
            OneDPlacedLabel {
                id: item.id.clone(),
                start,
                end,
                center,
                displacement,
                needs_leader,
            }
        })
        .collect()
}

/// Computes the nearest point on the boundary (or center if inside) of `rect` to `anchor`.
pub fn nearest_edge_point(rect: RectPtBaseline, anchor: (f64, f64)) -> (f64, f64) {
    let cx = rect.left + rect.width * 0.5;
    let cy = rect.top + rect.height * 0.5;
    let dx = anchor.0 - cx;
    let dy = anchor.1 - cy;
    let hw = (rect.width * 0.5).max(0.5);
    let hh = (rect.height * 0.5).max(0.5);
    if dx.abs() <= hw && dy.abs() <= hh {
        return anchor; // the label still covers its anchor: no line to draw
    }
    let tx = if dx.abs() > 1e-9 { hw / dx.abs() } else { f64::INFINITY };
    let ty = if dy.abs() > 1e-9 { hh / dy.abs() } else { f64::INFINITY };
    let t = tx.min(ty);
    (cx + dx * t, cy + dy * t)
}

/// A label that wants to sit next to a point of the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct PointLabel {
    pub anchor: (f64, f64),
    /// Half the size of the mark on that point.
    pub radius: f64,
    pub width: f64,
    pub height: f64,
    /// Higher ones choose their place first.
    pub priority: f64,
}

/// Every spot tried for a label, the most natural first: right against its point, then on wider and wider rings.
fn spots_around(label: &PointLabel, area: RectPtBaseline) -> Vec<(RectPtBaseline, f64)> {
    const RINGS: [f64; 7] = [10.0, 22.0, 36.0, 52.0, 72.0, 96.0, 124.0];
    let ((x, y), w, h) = (label.anchor, label.width, label.height);
    // The cost of a spot is its distance, plus how far it had to be pushed back into the area.
    let spot = |left: f64, top: f64, cost: f64, push_cost: f64| {
        let l = left.max(area.left).min((area.left + area.width - w).max(area.left));
        let t = top.max(area.top).min((area.top + area.height - h).max(area.top));
        (RectPtBaseline { left: l, top: t, width: w, height: h }, cost + (l - left).hypot(t - top) * push_cost)
    };
    let mut spots = vec![spot(x - w / 2.0, y - h / 2.0, 4.0, 0.25)];
    // Right at the point, and right at the rim of its mark.
    for gap in [4.0, 4.0 + label.radius] {
        spots.extend([
            spot(x - w / 2.0, y - h - gap, 0.5, 0.25),
            spot(x + gap, y - h / 2.0, 0.0, 0.25),
            spot(x - w / 2.0, y + gap, 1.5, 0.25),
            spot(x - w - gap, y - h / 2.0, 1.0, 0.25),
        ]);
    }
    for r in RINGS {
        for step in 0..12 {
            let (sin, cos) = (step as f64 * 30.0).to_radians().sin_cos();
            let (cx, cy) = (x + cos * (r + w * 0.5 + LABEL_PAD), y + sin * (r + h * 0.5 + LABEL_PAD));
            spots.push(spot(cx - w / 2.0, cy - h / 2.0, r * 0.6 + 2.0, 0.4));
        }
    }
    spots.sort_by(|a, b| a.1.total_cmp(&b.1));
    spots
}

/// Empty space kept around every label.
pub(crate) const LABEL_PAD: f64 = 2.0;

/// Places labels around their points, clear of each other and of `obstacles`. The same input always gives the same picture.
/// Two labels on top of each other are worse than a label on an obstacle, and that is worse than one on a line.
/// `lines` holds the points of the drawn lines, close enough together that no label fits between two of them.
// lean: compares every pair, a few ms for 60 labels in a release build; use a spatial index past a few hundred.
pub fn place_point_labels(
    labels: &[PointLabel],
    obstacles: &[RectPtBaseline],
    lines: &[RectPtBaseline],
    area: RectPtBaseline,
) -> Vec<RectPtBaseline> {
    let touches = |a: &RectPtBaseline, b: &RectPtBaseline| {
        a.left - LABEL_PAD <= b.left + b.width
            && a.left + a.width + LABEL_PAD >= b.left
            && a.top - LABEL_PAD <= b.top + b.height
            && a.top + a.height + LABEL_PAD >= b.top
    };
    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&labels[i], &labels[j]);
        b.priority.total_cmp(&a.priority).then(a.anchor.1.total_cmp(&b.anchor.1)).then(a.anchor.0.total_cmp(&b.anchor.0))
    });
    let spots: Vec<_> = labels.iter().map(|l| spots_around(l, area)).collect();
    let mut placed: Vec<Option<RectPtBaseline>> = vec![None; labels.len()];
    const ON_LABEL: usize = 1_000_000;
    let hits = |i: usize, rect: &RectPtBaseline, placed: &[Option<RectPtBaseline>]| {
        let on_labels = placed.iter().enumerate().filter(|(j, p)| *j != i && p.is_some_and(|p| touches(rect, &p))).count();
        let on = |rects: &[RectPtBaseline]| rects.iter().filter(|o| touches(rect, o)).count();
        on_labels * ON_LABEL + on(obstacles) * 1000 + on(lines)
    };
    // The first pass places everything, the others move what still touches something.
    let mut best_so_far = (usize::MAX, Vec::new());
    for pass in 0..60 {
        let mut moved = false;
        for &i in &order {
            let now = placed[i].map_or(usize::MAX, |rect| hits(i, &rect, &placed));
            if now == 0 {
                continue;
            }
            let mut best = (now, None);
            for (rect, _) in &spots[i] {
                let found = hits(i, rect, &placed);
                if found < best.0 {
                    best = (found, Some(*rect));
                }
                if found == 0 {
                    break;
                }
            }
            if best.1.is_none() && now >= ON_LABEL {
                // Stuck on another label: a spot on a different one may leave that one a way out.
                let all = &spots[i];
                let others = (0..all.len()).map(|k| all[(k + pass * 7) % all.len()].0).filter(|rect| Some(*rect) != placed[i]);
                best.1 = others.into_iter().find(|rect| hits(i, rect, &placed) / ON_LABEL <= now / ON_LABEL);
            }
            if best.1.is_some() {
                (placed[i], moved) = (best.1, true);
            }
        }
        let total: usize = (0..labels.len()).filter_map(|i| Some(hits(i, &placed[i]?, &placed))).sum();
        if total < best_so_far.0 {
            best_so_far = (total, placed.clone());
        }
        if !moved || (pass >= 4 && best_so_far.0 < ON_LABEL) {
            break;
        }
    }
    best_so_far.1.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_point_labels_land_where_the_original_solver_puts_them() {
        #[derive(Deserialize)]
        struct Box4 { x: f64, y: f64, width: f64, height: f64 }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Candidate { anchor_x: f64, anchor_y: f64, width: f64, height: f64, priority: f64 }
        #[derive(Deserialize)]
        struct Output { x: f64, y: f64 }
        #[derive(Deserialize)]
        struct Case { name: String, bounds: Box4, obstacles: Vec<Box4>, candidates: Vec<Candidate>, output: Vec<Output> }
        #[derive(Deserialize)]
        struct Golden { #[serde(rename = "resolveScatterLabels")] cases: Vec<Case> }

        let golden: Golden = serde_json::from_str(include_str!("../../../testdata/golden/math-label-solver.json")).unwrap();
        let rect = |b: &Box4| RectPtBaseline { left: b.x, top: b.y, width: b.width, height: b.height };
        for case in &golden.cases {
            let labels: Vec<PointLabel> = case
                .candidates
                .iter()
                .map(|c| PointLabel { anchor: (c.anchor_x, c.anchor_y), radius: 0.0, width: c.width, height: c.height, priority: c.priority })
                .collect();
            let obstacles: Vec<RectPtBaseline> = case.obstacles.iter().map(rect).collect();
            let placed = place_point_labels(&labels, &obstacles, &[], rect(&case.bounds));
            assert_eq!(placed.len(), case.output.len(), "{}", case.name);
            for (i, (got, want)) in placed.iter().zip(&case.output).enumerate() {
                let at = (got.left, got.top);
                assert!((at.0 - want.x).abs() < 1e-6 && (at.1 - want.y).abs() < 1e-6, "{} label {i}: {at:?} instead of {:?}", case.name, (want.x, want.y));
            }
        }
    }

    fn assert_zero_overlap(placed: &[OneDPlacedLabel], min_gap: f64, case_name: &str) {
        for pair in placed.windows(2) {
            assert!(
                pair[1].start >= pair[0].end + min_gap - 1e-6,
                "{case_name}: overlap between '{}' [{:.3},{:.3}] and '{}' [{:.3},{:.3}] (gap {min_gap})",
                pair[0].id, pair[0].start, pair[0].end, pair[1].id, pair[1].start, pair[1].end
            );
        }
    }

    #[test]
    fn oned_solve_zero_overlap_across_10_dense_edge_cases() {
        let cases: Vec<(&str, Vec<OneDLabelItem>, f64, Option<(f64, f64)>)> = vec![
            (
                "case01_identical_anchors",
                (0..6).map(|i| OneDLabelItem { id: format!("l{i}"), desired_center: 100.0, size: 12.0, seg_min: 99.0, seg_max: 101.0, anchor: 100.0 }).collect(),
                2.0, None,
            ),
            (
                "case02_bottom_cluster_clamped",
                (0..5).map(|i| OneDLabelItem { id: format!("l{i}"), desired_center: 195.0 + i as f64, size: 11.0, seg_min: 194.0, seg_max: 200.0, anchor: 197.0 }).collect(),
                1.5, Some((50.0, 200.0)),
            ),
            (
                "case03_top_cluster_clamped",
                (0..5).map(|i| OneDLabelItem { id: format!("l{i}"), desired_center: 50.0 + i as f64 * 0.5, size: 11.0, seg_min: 50.0, seg_max: 53.0, anchor: 51.0 }).collect(),
                2.0, Some((50.0, 200.0)),
            ),
            (
                "case04_tall_plus_4_tiny",
                vec![
                    OneDLabelItem { id: "tiny0".into(), desired_center: 51.0, size: 12.0, seg_min: 50.0, seg_max: 52.0, anchor: 51.0 },
                    OneDLabelItem { id: "tiny1".into(), desired_center: 53.0, size: 12.0, seg_min: 52.0, seg_max: 54.0, anchor: 53.0 },
                    OneDLabelItem { id: "tiny2".into(), desired_center: 55.0, size: 12.0, seg_min: 54.0, seg_max: 56.0, anchor: 55.0 },
                    OneDLabelItem { id: "tiny3".into(), desired_center: 57.0, size: 12.0, seg_min: 56.0, seg_max: 58.0, anchor: 57.0 },
                    OneDLabelItem { id: "tall".into(), desired_center: 150.0, size: 12.0, seg_min: 58.0, seg_max: 242.0, anchor: 150.0 },
                ],
                2.0, Some((40.0, 250.0)),
            ),
            (
                "case05_unsorted_input",
                vec![
                    OneDLabelItem { id: "c".into(), desired_center: 102.0, size: 12.0, seg_min: 100.0, seg_max: 104.0, anchor: 102.0 },
                    OneDLabelItem { id: "a".into(), desired_center: 98.0, size: 12.0, seg_min: 97.0, seg_max: 99.0, anchor: 98.0 },
                    OneDLabelItem { id: "b".into(), desired_center: 100.0, size: 12.0, seg_min: 99.0, seg_max: 101.0, anchor: 100.0 },
                ],
                2.0, None,
            ),
            (
                "case06_two_separate_clusters",
                vec![
                    OneDLabelItem { id: "a0".into(), desired_center: 20.0, size: 12.0, seg_min: 19.0, seg_max: 21.0, anchor: 20.0 },
                    OneDLabelItem { id: "a1".into(), desired_center: 22.0, size: 12.0, seg_min: 21.0, seg_max: 23.0, anchor: 22.0 },
                    OneDLabelItem { id: "b0".into(), desired_center: 180.0, size: 12.0, seg_min: 179.0, seg_max: 181.0, anchor: 180.0 },
                    OneDLabelItem { id: "b1".into(), desired_center: 182.0, size: 12.0, seg_min: 181.0, seg_max: 183.0, anchor: 182.0 },
                ],
                2.0, Some((0.0, 220.0)),
            ),
            (
                "case07_overflow_bounds_dense_12",
                (0..12).map(|i| OneDLabelItem { id: format!("s{i}"), desired_center: 50.0 + i as f64 * 4.0, size: 12.0, seg_min: 48.0 + i as f64 * 4.0, seg_max: 52.0 + i as f64 * 4.0, anchor: 50.0 + i as f64 * 4.0 }).collect(),
                2.0, Some((40.0, 140.0)),
            ),
            (
                "case08_variable_heights",
                vec![
                    OneDLabelItem { id: "v0".into(), desired_center: 100.0, size: 8.0, seg_min: 98.0, seg_max: 102.0, anchor: 100.0 },
                    OneDLabelItem { id: "v1".into(), desired_center: 104.0, size: 22.0, seg_min: 102.0, seg_max: 106.0, anchor: 104.0 },
                    OneDLabelItem { id: "v2".into(), desired_center: 108.0, size: 14.0, seg_min: 106.0, seg_max: 110.0, anchor: 108.0 },
                    OneDLabelItem { id: "v3".into(), desired_center: 112.0, size: 10.0, seg_min: 110.0, seg_max: 114.0, anchor: 112.0 },
                ],
                3.0, Some((60.0, 180.0)),
            ),
            (
                "case09_horizontal_bar_tight_pcts",
                vec![1.0, 1.5, 2.0, 0.5, 45.0, 50.0]
                    .into_iter()
                    .scan(0.0, |acc, v| {
                        let start = *acc * 3.0;
                        *acc += v;
                        let end = *acc * 3.0;
                        Some((start, end))
                    })
                    .enumerate()
                    .map(|(i, (s, e))| OneDLabelItem {
                        id: format!("h{i}"),
                        desired_center: (s + e) * 0.5,
                        size: 32.0,
                        seg_min: s,
                        seg_max: e,
                        anchor: (s + e) * 0.5,
                    })
                    .collect(),
                2.0, Some((0.0, 300.0)),
            ),
            (
                "case10_single_element",
                vec![OneDLabelItem { id: "only".into(), desired_center: 120.0, size: 12.0, seg_min: 100.0, seg_max: 140.0, anchor: 120.0 }],
                2.0, Some((0.0, 300.0)),
            ),
        ];

        assert_eq!(cases.len(), 10);
        for (name, items, gap, bounds) in &cases {
            let placed = one_d_solve(items, *gap, 4.0, *bounds);
            assert_eq!(placed.len(), items.len(), "{name}: count mismatch");
            assert_zero_overlap(&placed, *gap, name);
        }

        // Verify tiny segments displaced past threshold emit leader lines.
        let tiny_res = one_d_solve(&cases[0].1, 2.0, 4.0, None);
        assert!(tiny_res.iter().any(|p| p.needs_leader), "expected leader lines for identical-anchor stack");
    }

    #[test]
    fn manual_label_offset_snaps_back_within_radius() {
        assert_eq!(ManualLabelOffset { dx_pt: 5.0, dy_pt: 6.0 }.normalized(), None);
        assert_eq!(ManualLabelOffset { dx_pt: 10.0, dy_pt: 0.0 }.normalized(), None);
        assert_eq!(
            ManualLabelOffset { dx_pt: 18.0, dy_pt: -12.0 }.normalized(),
            Some(ManualLabelOffset { dx_pt: 18.0, dy_pt: -12.0 })
        );
    }

    #[test]
    fn a_crowd_at_the_end_does_not_push_a_lonely_label_out_at_the_start() {
        let item = |id: &str, at: f64| OneDLabelItem { id: id.into(), desired_center: at, size: 20.0, seg_min: at, seg_max: at, anchor: at };
        let placed = one_d_solve(&[item("a", 10.0), item("b", 95.0), item("c", 99.0)], 2.0, 6.0, Some((0.0, 100.0)));
        assert_eq!(placed.iter().map(|p| (p.start, p.end)).collect::<Vec<_>>(), [(0.0, 20.0), (58.0, 78.0), (80.0, 100.0)]);
    }
}
