//! Marimekko layout: column widths, small series folded into "Other", and labels for thin slices.

use crate::sequence::{SequenceSeriesData, PART_OTHER};

/// `(start, width)` of each column. Widths follow the column totals and fill `length` exactly.
pub fn column_slots(totals: &[f64], start: f64, length: f64) -> Vec<(f64, f64)> {
    let sum: f64 = totals.iter().sum();
    let mut at = start;
    totals
        .iter()
        .map(|t| {
            let w = if sum > 0.0 { length * t / sum } else { length / totals.len() as f64 };
            let slot = (at, w);
            at += w;
            slot
        })
        .collect()
}

/// Folds every series below `threshold_pct` of the whole chart into one "Other", drawn last.
/// A single small series stays as it is: renaming it to "Other" would only hide its name.
pub fn fold_small(
    series: Vec<(usize, SequenceSeriesData)>,
    threshold_pct: u8,
) -> Vec<(usize, SequenceSeriesData)> {
    let total = |s: &SequenceSeriesData| s.values.iter().sum::<f64>();
    let limit = series.iter().map(|(_, s)| total(s)).sum::<f64>() * threshold_pct as f64 / 100.0;
    if series.iter().filter(|(_, s)| total(s) < limit).count() < 2 {
        return series;
    }
    let (small, mut kept): (Vec<_>, Vec<_>) = series.into_iter().partition(|(_, s)| total(s) < limit);
    let cats = small.iter().map(|(_, s)| s.values.len()).max().unwrap_or(0);
    let values = (0..cats).map(|c| small.iter().map(|(_, s)| s.values.get(c).copied().unwrap_or(0.0)).sum()).collect();
    kept.push((PART_OTHER, SequenceSeriesData { name: "Other".into(), values }));
    kept
}

pub type Box4 = (f64, f64, f64, f64);

/// Finds the free spot nearest to `anchor` for a `w` x `h` label inside `area`, clear of `taken`.
/// Boxes are `(left, top, right, bottom)`. With no free spot at all the label stays on its anchor.
pub fn free_spot(anchor: (f64, f64), w: f64, h: f64, area: Box4, taken: &[Box4]) -> Box4 {
    let at = |dx: f64, dy: f64| {
        let left = (anchor.0 + dx - w * 0.5).min(area.2 - w).max(area.0);
        let top = (anchor.1 + dy - h * 0.5).min(area.3 - h).max(area.1);
        (left, top, left + w, top + h)
    };
    let free = |b: &Box4| taken.iter().all(|t| b.0 >= t.2 || b.2 <= t.0 || b.1 >= t.3 || b.3 <= t.1);
    let mut steps: Vec<(f64, f64)> = (-40..=40)
        .flat_map(|i| (-12..=12).map(move |j| (j as f64 * w * 0.25, i as f64 * 3.0)))
        .collect();
    steps.sort_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)));
    steps.into_iter().map(|(dx, dy)| at(dx, dy)).find(free).unwrap_or_else(|| at(0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(idx: usize, name: &str, values: &[f64]) -> (usize, SequenceSeriesData) {
        (idx, SequenceSeriesData { name: name.into(), values: values.to_vec() })
    }

    #[test]
    fn column_widths_follow_the_totals_and_fill_the_chart_exactly() {
        let slots = column_slots(&[473.0, 211.0, 98.5, 17.5], 42.0, 312.0);
        assert!((slots.iter().map(|s| s.1).sum::<f64>() - 312.0).abs() < 1e-9);
        assert!((slots[0].1 / slots[1].1 - 473.0 / 211.0).abs() < 1e-9);
        for pair in slots.windows(2) {
            assert!((pair[0].0 + pair[0].1 - pair[1].0).abs() < 1e-9, "columns touch");
        }
        assert_eq!(column_slots(&[0.0, 0.0], 0.0, 10.0), [(0.0, 5.0), (5.0, 5.0)]);
    }

    #[test]
    fn small_series_become_one_other_without_losing_any_value() {
        let all = vec![series(0, "A", &[60.0, 50.0]), series(1, "B", &[2.0, 1.0]), series(2, "C", &[40.0, 41.0]), series(3, "D", &[3.0, 3.0])];
        let folded = fold_small(all.clone(), 5);
        assert_eq!(folded.iter().map(|(i, s)| (*i, s.name.as_str())).collect::<Vec<_>>(), [(0, "A"), (2, "C"), (PART_OTHER, "Other")]);
        assert_eq!(folded[2].1.values, [5.0, 4.0]);
        assert_eq!(fold_small(all.clone(), 0), all, "off");
        // Only B is below 2%: it keeps its name and its place.
        assert_eq!(fold_small(all.clone(), 2), all);
    }

    #[test]
    fn a_callout_takes_the_nearest_free_spot_inside_the_chart() {
        let area = (0.0, 0.0, 200.0, 100.0);
        assert_eq!(free_spot((50.0, 50.0), 20.0, 10.0, area, &[]), (40.0, 45.0, 60.0, 55.0));
        let taken = [(30.0, 40.0, 70.0, 60.0)];
        let b = free_spot((50.0, 50.0), 20.0, 10.0, area, &taken);
        assert!(b.0 >= 70.0 || b.2 <= 30.0 || b.1 >= 60.0 || b.3 <= 40.0, "{b:?}");
        assert!((b.0 + 10.0 - 50.0).hypot(b.1 + 5.0 - 50.0) < 25.0, "far away: {b:?}");
        let edge = free_spot((199.0, 99.0), 20.0, 10.0, area, &[]);
        assert_eq!(edge, (180.0, 90.0, 200.0, 100.0));
    }
}
