//! Waterfall (bridge) maths: running levels, totals, and rounded labels that still add up.

use cc_core::math::tc_round_1d;

#[derive(Debug, Clone, PartialEq)]
pub struct WaterfallColumn {
    /// A total stands on the axis; a step floats at the running level.
    pub is_total: bool,
    /// The numbers typed for this column, one per series. All zero in a computed total.
    pub parts: Vec<f64>,
    /// `parts` rounded for display.
    pub shown_parts: Vec<f64>,
    /// Level the column starts from: the running level, or zero for a total.
    pub start: f64,
    /// Level the next column continues from.
    pub end: f64,
    /// `end` rounded for display. Every shown total is the sum of the shown steps before it.
    pub shown_end: f64,
}

impl WaterfallColumn {
    /// What the label over the column says: the change of a step, the level of a total.
    pub fn shown(&self) -> f64 {
        if self.is_total {
            self.shown_end
        } else {
            self.shown_parts.iter().sum()
        }
    }

    /// The same number before rounding.
    pub fn value(&self) -> f64 {
        if self.is_total {
            self.end
        } else {
            self.parts.iter().sum()
        }
    }

    /// Lowest and highest value the column covers. Losses hang below the starting level, gains stand on it.
    pub fn range(&self) -> (f64, f64) {
        if self.is_computed_total() {
            return (self.end.min(0.0), self.end.max(0.0));
        }
        let gains: f64 = self.parts.iter().filter(|v| **v > 0.0).sum();
        let losses: f64 = self.parts.iter().filter(|v| **v < 0.0).sum();
        (self.start + losses, self.start + gains)
    }

    pub fn is_computed_total(&self) -> bool {
        self.is_total && self.parts.iter().all(|v| *v == 0.0)
    }
}

/// `parts[column][series]` and which columns are totals. A total without numbers shows the running level;
/// one with numbers states a new level, and the bridge goes on from there.
impl WaterfallColumn {
    /// Every number of the step multiplied by `by`.
    pub(crate) fn times(mut self, by: f64) -> Self {
        self.parts.iter_mut().chain(&mut self.shown_parts).for_each(|v| *v *= by);
        (self.start, self.end, self.shown_end) = (self.start * by, self.end * by, self.shown_end * by);
        self
    }
}

pub fn solve(parts: &[Vec<f64>], totals: &[bool], decimals: Option<i32>) -> Vec<WaterfallColumn> {
    let mut out: Vec<WaterfallColumn> = Vec::with_capacity(parts.len());
    let mut level = 0.0;
    // Columns since the last total are rounded together, so that they add up to the next one.
    let mut open_from = 0;
    let mut shown_level = 0.0;
    let mut open_level = 0.0;
    for (c, col) in parts.iter().enumerate() {
        let is_total = totals.get(c).copied().unwrap_or(false);
        if is_total {
            shown_level = close(&mut out[open_from..], open_level, shown_level, decimals);
            open_from = c + 1;
        }
        let stated = col.iter().any(|v| *v != 0.0);
        let start = if is_total { 0.0 } else { level };
        level = if is_total && !stated { level } else { start + col.iter().sum::<f64>() };
        let mut column = WaterfallColumn {
            is_total,
            parts: col.clone(),
            shown_parts: col.clone(),
            start,
            end: level,
            shown_end: shown_level,
        };
        if is_total {
            if stated {
                column.shown_parts = decimals.map_or_else(|| col.clone(), |d| tc_round_1d(col, d));
                shown_level = column.shown_parts.iter().sum();
                column.shown_end = shown_level;
            }
            open_level = level;
        }
        out.push(column);
    }
    close(&mut out[open_from..], open_level, shown_level, decimals);
    out
}

/// Rounds the steps after a total so that shown level + shown steps = the next shown level, and returns that.
fn close(steps: &mut [WaterfallColumn], level: f64, shown_level: f64, decimals: Option<i32>) -> f64 {
    let mut values: Vec<f64> = steps.iter().flat_map(|s| s.parts.iter().copied()).collect();
    if let Some(d) = decimals {
        // The largest step absorbs what rounding already took from the level, where it is noticed least.
        if let Some(largest) = values.iter_mut().max_by(|a, b| a.abs().total_cmp(&b.abs())) {
            *largest += level - shown_level;
        }
        values = tc_round_1d(&values, d);
    }
    let mut rest = values.into_iter();
    let mut shown = shown_level;
    for s in steps {
        s.shown_parts = rest.by_ref().take(s.parts.len()).collect();
        shown += s.shown_parts.iter().sum::<f64>();
        s.shown_end = shown;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(values: &[f64], totals: &[usize], decimals: Option<i32>) -> Vec<WaterfallColumn> {
        let parts: Vec<Vec<f64>> = values.iter().map(|v| vec![*v]).collect();
        let marks: Vec<bool> = (0..values.len()).map(|c| totals.contains(&c)).collect();
        solve(&parts, &marks, decimals)
    }

    #[test]
    fn steps_float_and_a_blank_total_shows_the_running_level() {
        let w = single(&[420.0, 60.0, 35.0, -28.0, -47.0, 0.0, -15.0, 0.0], &[0, 5, 7], Some(0));
        assert_eq!(w.iter().map(|c| c.end).collect::<Vec<_>>(), [420.0, 480.0, 515.0, 487.0, 440.0, 440.0, 425.0, 425.0]);
        assert_eq!(w[1].range(), (420.0, 480.0));
        assert_eq!(w[3].range(), (487.0, 515.0));
        assert_eq!(w[5].range(), (0.0, 440.0));
        assert_eq!([w[3].shown(), w[5].shown(), w[7].shown()], [-28.0, 440.0, 425.0]);
    }

    #[test]
    fn a_step_can_cross_zero_and_a_total_can_be_negative() {
        let w = single(&[20.0, -50.0, 0.0, 45.0, 0.0], &[0, 2, 4], Some(0));
        assert_eq!(w[1].range(), (-30.0, 20.0));
        assert_eq!((w[2].range(), w[2].shown()), ((-30.0, 0.0), -30.0));
        assert_eq!((w[3].range(), w[4].shown()), ((-30.0, 15.0), 15.0));
    }

    #[test]
    fn a_stacked_step_keeps_gains_and_losses_apart_and_ends_at_their_sum() {
        let w = solve(&[vec![100.0, 0.0], vec![30.0, -12.0], vec![0.0, 0.0]], &[true, false, true], Some(0));
        assert_eq!((w[1].range(), w[1].end), ((88.0, 130.0), 118.0));
        assert_eq!(w[1].shown(), 18.0);
        assert_eq!(w[2].shown(), 118.0);
    }

    #[test]
    fn a_total_with_numbers_restarts_the_bridge_at_that_level() {
        let w = single(&[100.0, 10.0, 200.0, 5.0, 0.0], &[0, 2, 4], Some(0));
        assert_eq!((w[2].range(), w[3].range()), ((0.0, 200.0), (200.0, 205.0)));
        assert_eq!(w[4].shown(), 205.0);
    }

    #[test]
    fn rounded_steps_always_add_up_to_the_rounded_totals() {
        let values = [100.4, 10.4, 20.4, -5.3, 0.0, 7.45, 3.45, -2.35, 0.0, 1.5, 1.5];
        let totals = [0, 4, 8];
        for decimals in [0, 1] {
            let w = single(&values, &totals, Some(decimals));
            let mut sum = 0.0;
            for col in &w {
                if col.is_total && col.is_computed_total() {
                    assert!((col.shown() - sum).abs() < 1e-9, "{sum} vs {col:?}");
                    assert!((col.shown() - col.end).abs() <= 0.5 * 10f64.powi(-decimals) + 1e-9);
                } else if col.is_total {
                    sum = col.shown();
                } else {
                    sum += col.shown();
                    assert!((col.shown() - col.value()).abs() <= 1.5 * 10f64.powi(-decimals), "{col:?}");
                }
            }
        }
        // Without rounding the labels show the numbers as they are.
        assert_eq!(single(&values, &totals, None)[1].shown(), 10.4);
    }
}
