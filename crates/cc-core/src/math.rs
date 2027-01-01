//! Consulting math utilities: Hamilton `tc_round_1d`, bipartite min-cost flow `tc_round_2d`,
//! CAGR, delta, quartile, and metric formatting functions matching golden vectors.

use crate::decimals::swap_dot_comma;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const TIE_EPS: f64 = 1e-12;

fn normalize_neg_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// An `f64` this large holds no fraction, so there is nothing to round. Below it the whole-number
/// sums of the rounding cannot overflow, whatever a deck holds.
fn too_large_to_round<'a>(values: impl Iterator<Item = &'a f64>, scale: f64) -> bool {
    let total: f64 = values.filter(|v| v.is_finite()).map(|v| (v * scale).abs()).sum();
    total.is_nan() || total >= (1u64 << 53) as f64
}

fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Hamilton largest-remainder 1D rounding preserving the rounded total sum.
pub fn tc_round_1d(values: &[f64], decimals: i32) -> Vec<f64> {
    if values.is_empty() {
        return Vec::new();
    }
    let safe_dec = decimals.max(0);
    let scale = 10f64.powi(safe_dec);
    if too_large_to_round(values.iter(), scale) {
        return values.iter().map(|&v| finite_or_zero(v)).collect();
    }
    let scaled: Vec<f64> = values
        .iter()
        .map(|&v| if v.is_finite() { v * scale } else { 0.0 })
        .collect();
    let raw_sum_scaled: f64 = scaled.iter().sum();
    let target_int_sum = raw_sum_scaled.round() as i64;

    let mut floors: Vec<i64> = Vec::with_capacity(scaled.len());
    let mut remainders: Vec<(usize, f64)> = Vec::with_capacity(scaled.len());
    let mut floor_sum: i64 = 0;

    for (i, &s) in scaled.iter().enumerate() {
        let f = s.floor() as i64;
        floors.push(f);
        floor_sum += f;
        remainders.push((i, s - s.floor()));
    }

    let mut deficit = target_int_sum - floor_sum;
    remainders.sort_by(|a, b| {
        let diff = b.1 - a.1;
        if diff.abs() > TIE_EPS {
            diff.total_cmp(&0.0)
        } else {
            a.0.cmp(&b.0)
        }
    });

    if deficit > 0 {
        for &(idx, _) in remainders.iter().take(deficit as usize) {
            floors[idx] += 1;
        }
    } else if deficit < 0 {
        for &(idx, _) in remainders.iter().rev() {
            if deficit >= 0 {
                break;
            }
            floors[idx] -= 1;
            deficit += 1;
        }
    }

    floors
        .into_iter()
        .map(|f| normalize_neg_zero(f as f64 / scale))
        .collect()
}

/// Bipartite augmenting-path 2D rounding preserving both row and column totals.
pub fn tc_round_2d(matrix: &[Vec<f64>], decimals: i32) -> Vec<Vec<f64>> {
    let num_rows = matrix.len();
    if num_rows == 0 {
        return Vec::new();
    }
    let num_cols = matrix.iter().map(|r| r.len()).max().unwrap_or(0);
    if num_cols == 0 {
        return matrix.iter().map(|_| Vec::new()).collect();
    }

    let safe_dec = decimals.max(0);
    let scale = 10f64.powi(safe_dec);
    if too_large_to_round(matrix.iter().flatten(), scale) {
        let cell = |row: &Vec<f64>, c: usize| finite_or_zero(row.get(c).copied().unwrap_or(0.0));
        return matrix.iter().map(|row| (0..num_cols).map(|c| cell(row, c)).collect()).collect();
    }

    let mut scaled = vec![vec![0.0; num_cols]; num_rows];
    for (r, row) in matrix.iter().enumerate() {
        for (c, &val) in row.iter().enumerate() {
            scaled[r][c] = if val.is_finite() { val * scale } else { 0.0 };
        }
    }

    let raw_row_sums: Vec<f64> = scaled
        .iter()
        .map(|row| row.iter().sum::<f64>() / scale)
        .collect();
    let raw_col_sums: Vec<f64> = (0..num_cols)
        .map(|c| (0..num_rows).map(|r| scaled[r][c]).sum::<f64>() / scale)
        .collect();

    let target_row_ints: Vec<i64> = tc_round_1d(&raw_row_sums, safe_dec)
        .into_iter()
        .map(|v| (v * scale).round() as i64)
        .collect();
    let mut target_col_ints: Vec<i64> = tc_round_1d(&raw_col_sums, safe_dec)
        .into_iter()
        .map(|v| (v * scale).round() as i64)
        .collect();

    // Reconcile grand totals if float boundaries differed by ±1.
    let grand_row: i64 = target_row_ints.iter().sum();
    let grand_col: i64 = target_col_ints.iter().sum();
    if grand_row != grand_col && num_cols > 0 {
        let mut diff = grand_row - grand_col;
        let mut col_rems: Vec<(usize, f64)> = raw_col_sums
            .iter()
            .enumerate()
            .map(|(c, &raw)| (c, raw * scale - target_col_ints[c] as f64))
            .collect();
        col_rems.sort_by(|a, b| {
            if diff > 0 {
                b.1.total_cmp(&a.1)
            } else {
                a.1.total_cmp(&b.1)
            }
        });
        for &(c, _) in &col_rems {
            if diff == 0 {
                break;
            }
            if diff > 0 {
                target_col_ints[c] += 1;
                diff -= 1;
            } else {
                target_col_ints[c] -= 1;
                diff += 1;
            }
        }
    }

    let mut grid = vec![vec![0i64; num_cols]; num_rows];
    let mut rounded_up = vec![vec![false; num_cols]; num_rows];
    for r in 0..num_rows {
        for c in 0..num_cols {
            grid[r][c] = scaled[r][c].floor() as i64;
        }
    }

    let mut row_deficit: Vec<i64> = (0..num_rows)
        .map(|r| target_row_ints[r] - grid[r].iter().sum::<i64>())
        .collect();
    let mut col_deficit: Vec<i64> = (0..num_cols)
        .map(|c| {
            let floor_sum: i64 = (0..num_rows).map(|r| grid[r][c]).sum();
            target_col_ints[c] - floor_sum
        })
        .collect();

    // Step 1: Greedy +1 by descending fractional remainder with row-major tie-break.
    let mut cells: Vec<(usize, usize, f64)> = Vec::with_capacity(num_rows * num_cols);
    for r in 0..num_rows {
        for c in 0..num_cols {
            cells.push((r, c, scaled[r][c] - grid[r][c] as f64));
        }
    }
    cells.sort_by(|a, b| {
        let diff = b.2 - a.2;
        if diff.abs() > TIE_EPS {
            diff.total_cmp(&0.0)
        } else if a.0 != b.0 {
            a.0.cmp(&b.0)
        } else {
            a.1.cmp(&b.1)
        }
    });

    for (r, c, _) in cells {
        if row_deficit[r] > 0 && col_deficit[c] > 0 {
            grid[r][c] += 1;
            rounded_up[r][c] = true;
            row_deficit[r] -= 1;
            col_deficit[c] -= 1;
        }
    }

    // Step 2: Bipartite augmenting-path flips for any remaining positive deficits.
    for start_row in 0..num_rows {
        let mut guard = 0usize;
        while row_deficit[start_row] > 0 && guard < num_cols + 2 {
            guard += 1;
            let mut visited_row = vec![false; num_rows];
            let mut visited_col = vec![false; num_cols];
            let mut parent_row_for_col = vec![usize::MAX; num_cols];
            let mut parent_col_for_row = vec![usize::MAX; num_rows];
            let mut q = VecDeque::new();
            q.push_back(start_row);
            visited_row[start_row] = true;

            let mut found_col: Option<usize> = None;
            while let Some(r) = q.pop_front() {
                if found_col.is_some() {
                    break;
                }
                for c in 0..num_cols {
                    if visited_col[c] || rounded_up[r][c] {
                        continue;
                    }
                    visited_col[c] = true;
                    parent_row_for_col[c] = r;
                    if col_deficit[c] > 0 {
                        found_col = Some(c);
                        break;
                    }
                    for nr in 0..num_rows {
                        if !visited_row[nr] && rounded_up[nr][c] {
                            visited_row[nr] = true;
                            parent_col_for_row[nr] = c;
                            q.push_back(nr);
                        }
                    }
                }
            }

            let Some(mut c) = found_col else {
                break;
            };
            col_deficit[c] -= 1;
            loop {
                let r = parent_row_for_col[c];
                if r == usize::MAX {
                    break;
                }
                grid[r][c] += 1;
                rounded_up[r][c] = true;
                let prev_col = parent_col_for_row[r];
                if prev_col == usize::MAX {
                    row_deficit[r] -= 1;
                    break;
                }
                grid[r][prev_col] -= 1;
                rounded_up[r][prev_col] = false;
                c = prev_col;
            }
        }
    }

    grid.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|v| normalize_neg_zero(v as f64 / scale))
                .collect()
        })
        .collect()
}

pub fn compute_cagr(start: f64, end: f64, years: f64) -> Option<f64> {
    if !start.is_finite()
        || !end.is_finite()
        || !years.is_finite()
        || start <= 0.0
        || end <= 0.0
        || years <= 0.0
    {
        return None;
    }
    Some((end / start).powf(1.0 / years) - 1.0)
}

pub fn compute_pct_delta(base: f64, target: f64) -> Option<f64> {
    if !base.is_finite() || !target.is_finite() || base == 0.0 {
        return None;
    }
    Some((target - base) / base)
}

pub fn compute_pp_delta(base: f64, target: f64) -> f64 {
    normalize_neg_zero(target - base)
}

pub fn compute_percent_of_base(value: f64, base: f64) -> Option<f64> {
    if !value.is_finite() || !base.is_finite() || base == 0.0 {
        return None;
    }
    Some((value / base) * 100.0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalogQuartiles {
    pub p25: Vec<f64>,
    pub median: Vec<f64>,
    pub p75: Vec<f64>,
}

fn linear_quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = (sorted.len() - 1) as f64 * q;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
    }
}

pub fn compute_analog_quartiles(series: &[Vec<f64>]) -> AnalogQuartiles {
    if series.is_empty() {
        return AnalogQuartiles {
            p25: Vec::new(),
            median: Vec::new(),
            p75: Vec::new(),
        };
    }
    let cols = series.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut p25 = Vec::with_capacity(cols);
    let mut median = Vec::with_capacity(cols);
    let mut p75 = Vec::with_capacity(cols);
    for c in 0..cols {
        let mut col_vals: Vec<f64> = series
            .iter()
            .filter_map(|row| row.get(c).copied().filter(|v| v.is_finite()))
            .collect();
        col_vals.sort_by(f64::total_cmp);
        p25.push(linear_quantile(&col_vals, 0.25));
        median.push(linear_quantile(&col_vals, 0.50));
        p75.push(linear_quantile(&col_vals, 0.75));
    }
    AnalogQuartiles { p25, median, p75 }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatMetricOptions {
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub suffix: Option<String>,
    #[serde(default)]
    pub decimals: Option<i32>,
    #[serde(default)]
    pub show_sign: Option<bool>,
    /// `1.234,56` instead of `1,234.56`.
    #[serde(default)]
    pub decimal_comma: bool,
}

fn format_with_thousands(abs_val: f64, decimals: usize) -> String {
    let raw = format!("{abs_val:.decimals$}");
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (raw.as_str(), None),
    };
    let mut grouped = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let int_out: String = grouped.chars().rev().collect();
    match frac_part {
        Some(f) => format!("{int_out}.{f}"),
        None => int_out,
    }
}

pub fn format_metric(value: Option<f64>, options: &FormatMetricOptions) -> String {
    let Some(raw) = value.filter(|v| v.is_finite()) else {
        return "N/A".to_string();
    };
    let decimals = options.decimals.unwrap_or(1).max(0) as usize;
    let factor = 10f64.powi(decimals as i32);
    let rounded = normalize_neg_zero((raw * factor).round() / factor);
    let prefix = options.prefix.as_deref().unwrap_or("");
    let suffix = options.suffix.as_deref().unwrap_or("");
    let show_sign = options.show_sign.unwrap_or(false);
    let sign = if rounded < 0.0 {
        "-"
    } else if show_sign && rounded > 0.0 {
        "+"
    } else {
        ""
    };
    let num = format_with_thousands(rounded.abs(), decimals);
    let num = if options.decimal_comma { swap_dot_comma(&num) } else { num };
    format!("{sign}{prefix}{num}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct TcRound1DCase {
        name: String,
        input: Vec<f64>,
        decimals: i32,
        output: Vec<f64>,
    }

    #[derive(Deserialize)]
    struct TcRound2DCase {
        name: String,
        input: Vec<Vec<f64>>,
        decimals: i32,
        output: Vec<Vec<f64>>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct TcRoundGolden {
        tc_round1_d: Vec<TcRound1DCase>,
        tc_round2_d: Vec<TcRound2DCase>,
    }

    #[derive(Deserialize)]
    struct CagrCase {
        start: f64,
        end: f64,
        years: f64,
        output: Option<f64>,
    }

    #[derive(Deserialize)]
    struct DeltaCase {
        base: f64,
        target: f64,
        output: Option<f64>,
    }

    #[derive(Deserialize)]
    struct PpCase {
        base: f64,
        target: f64,
        output: f64,
    }

    #[derive(Deserialize)]
    struct PctBaseCase {
        value: f64,
        base: f64,
        output: Option<f64>,
    }

    #[derive(Deserialize)]
    struct QuartileCase {
        input: Vec<Vec<f64>>,
        output: AnalogQuartiles,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct FormatCase {
        input: Option<f64>,
        is_na_n: bool,
        options: FormatMetricOptions,
        output: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CagrGolden {
        compute_cagr: Vec<CagrCase>,
        compute_pct_delta: Vec<DeltaCase>,
        compute_pp_delta: Vec<PpCase>,
        compute_percent_of_base: Vec<PctBaseCase>,
        compute_analog_quartiles: Vec<QuartileCase>,
        format_metric: Vec<FormatCase>,
    }

    fn assert_close(a: f64, b: f64, tol: f64, ctx: &str) {
        assert!(
            (a - b).abs() <= tol,
            "{ctx}: expected {b}, got {a} (diff {})",
            (a - b).abs()
        );
    }

    #[test]
    fn golden_tcround_1d_and_2d_exact_parity() {
        let raw = include_str!("../../../testdata/golden/math-tcround.json");
        let golden: TcRoundGolden = serde_json::from_str(raw).unwrap();

        for case in &golden.tc_round1_d {
            let actual = tc_round_1d(&case.input, case.decimals);
            assert_eq!(actual.len(), case.output.len(), "1D case {}", case.name);
            for (i, (&a, &e)) in actual.iter().zip(case.output.iter()).enumerate() {
                assert_close(a, e, 1e-9, &format!("1D {}[{}]", case.name, i));
                if a == 0.0 {
                    assert!(a.is_sign_positive(), "1D {}[{}] produced -0.0", case.name, i);
                }
            }
        }

        for case in &golden.tc_round2_d {
            let actual = tc_round_2d(&case.input, case.decimals);
            assert_eq!(actual.len(), case.output.len(), "2D case {}", case.name);
            for (r, (ar, er)) in actual.iter().zip(case.output.iter()).enumerate() {
                assert_eq!(ar.len(), er.len(), "2D case {} row {}", case.name, r);
                for (c, (&a, &e)) in ar.iter().zip(er.iter()).enumerate() {
                    assert_close(a, e, 1e-9, &format!("2D {}[{},{}]", case.name, r, c));
                }
            }
            // Verify both row sums and column sums equal rounded targets.
            if !case.input.is_empty() && !case.input[0].is_empty() {
                let cols = case.input[0].len();
                let r_sums: Vec<f64> = case.input.iter().map(|r| r.iter().sum()).collect();
                let r_expected = tc_round_1d(&r_sums, case.decimals);
                for (r, &exp) in r_expected.iter().enumerate() {
                    let got: f64 = actual[r].iter().sum();
                    assert_close(got, exp, 1e-9, &format!("2D {} row sum {}", case.name, r));
                }
                let c_sums: Vec<f64> = (0..cols)
                    .map(|c| case.input.iter().map(|r| r[c]).sum())
                    .collect();
                let c_expected = tc_round_1d(&c_sums, case.decimals);
                for (c, &exp) in c_expected.iter().enumerate() {
                    let got: f64 = actual.iter().map(|r| r[c]).sum();
                    assert_close(got, exp, 1e-9, &format!("2D {} col sum {}", case.name, c));
                }
            }
        }
    }

    #[test]
    fn numbers_too_large_to_round_are_left_as_they_are() {
        // A damaged or a strange deck can hold any number: rounding must not overflow.
        let huge = [1e308, 1e308, -1e308];
        for decimals in [0, 2, i32::MAX] {
            assert_eq!(tc_round_1d(&huge, decimals), huge.to_vec(), "{decimals} decimals");
            assert_eq!(tc_round_1d(&[-1e19, -1e19], decimals), vec![-1e19, -1e19], "{decimals} decimals");
            assert_eq!(
                tc_round_2d(&[huge.to_vec(), huge.to_vec()], decimals),
                vec![huge.to_vec(), huge.to_vec()],
                "{decimals} decimals"
            );
        }
    }

    #[test]
    fn tc_round_2d_preserves_row_and_column_totals_across_200_matrices() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..200 {
            let (rows, cols) = (2 + (next() % 6) as usize, 2 + (next() % 6) as usize);
            let decimals = (next() % 3) as i32;
            let m: Vec<Vec<f64>> = (0..rows)
                .map(|_| (0..cols).map(|_| (next() % 100_000) as f64 / 997.0).collect())
                .collect();
            let out = tc_round_2d(&m, decimals);
            let unit = 10f64.powi(-decimals);
            let row_sums: Vec<f64> = m.iter().map(|r| r.iter().sum()).collect();
            let col_sums: Vec<f64> = (0..cols).map(|c| m.iter().map(|r| r[c]).sum()).collect();
            for (r, exp) in tc_round_1d(&row_sums, decimals).into_iter().enumerate() {
                assert_close(out[r].iter().sum(), exp, 1e-7, &format!("case {case} row {r}"));
            }
            for (c, exp) in tc_round_1d(&col_sums, decimals).into_iter().enumerate() {
                assert_close(out.iter().map(|r| r[c]).sum(), exp, 1e-7, &format!("case {case} col {c}"));
            }
            for r in 0..rows {
                for c in 0..cols {
                    assert!((out[r][c] - m[r][c]).abs() < unit + 1e-7, "case {case} [{r},{c}] moved more than one unit");
                }
            }
        }
    }

    #[test]
    fn golden_cagr_and_metrics_exact_parity() {
        let raw = include_str!("../../../testdata/golden/math-cagr.json");
        let golden: CagrGolden = serde_json::from_str(raw).unwrap();

        for (i, case) in golden.compute_cagr.iter().enumerate() {
            let actual = compute_cagr(case.start, case.end, case.years);
            match (actual, case.output) {
                (Some(a), Some(e)) => assert_close(a, e, 1e-12, &format!("cagr[{i}]")),
                (None, None) => {}
                (a, e) => panic!("cagr[{i}]: got {a:?}, expected {e:?}"),
            }
        }

        for (i, case) in golden.compute_pct_delta.iter().enumerate() {
            let actual = compute_pct_delta(case.base, case.target);
            match (actual, case.output) {
                (Some(a), Some(e)) => assert_close(a, e, 1e-12, &format!("pct_delta[{i}]")),
                (None, None) => {}
                (a, e) => panic!("pct_delta[{i}]: got {a:?}, expected {e:?}"),
            }
        }

        for (i, case) in golden.compute_pp_delta.iter().enumerate() {
            assert_close(compute_pp_delta(case.base, case.target), case.output, 1e-12, &format!("pp_delta[{i}]"));
        }

        for (i, case) in golden.compute_percent_of_base.iter().enumerate() {
            let actual = compute_percent_of_base(case.value, case.base);
            match (actual, case.output) {
                (Some(a), Some(e)) => assert_close(a, e, 1e-12, &format!("pct_of_base[{i}]")),
                (None, None) => {}
                (a, e) => panic!("pct_of_base[{i}]: got {a:?}, expected {e:?}"),
            }
        }

        for (i, case) in golden.compute_analog_quartiles.iter().enumerate() {
            let actual = compute_analog_quartiles(&case.input);
            assert_eq!(actual, case.output, "quartiles[{i}]");
        }

        for (i, case) in golden.format_metric.iter().enumerate() {
            let val = if case.is_na_n { None } else { case.input };
            let actual = format_metric(val, &case.options);
            assert_eq!(actual, case.output, "format_metric[{i}]");
        }
    }
}
