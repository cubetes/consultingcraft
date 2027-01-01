//! From numbers to a few colors: where a new color begins, and which one it is.

use crate::palette::readable_on;
use crate::sequence::SequenceChartModel;
use crate::style::mix;
use crate::tint::{apart, lab};

/// A number without the dust of floating point, so that 0.1 × 3 is where 0.3 is.
fn clean(v: f64) -> f64 {
    format!("{v:.9e}").parse().unwrap_or(v)
}

/// How far a number is from a round one. 20 is read faster than 25, and 25 faster than 23.
fn odd(v: f64) -> f64 {
    let digits = format!("{:.5e}", v.abs());
    let digits: u32 = digits.split('e').next().unwrap_or("").replace('.', "").trim_end_matches('0').parse().unwrap_or(0);
    match digits {
        0 | 1 | 2 | 5 => 0.0,
        3 | 4 | 6 | 8 | 25 => 0.1,
        15 | 75 => 0.15,
        d if d < 100 && d % 5 == 0 => 0.25,
        7 | 9 | 12 => 0.35,
        d if d < 100 => 0.5,
        _ => 1.0,
    }
}

/// Round numbers at which a new color begins, so that every color has about as many of the values and none is empty.
/// `least` is the smallest step the chart shows: a limit between two numbers it can write would only confuse.
pub(crate) fn limits(values: &[f64], least: f64) -> Vec<f64> {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    let mut different = values.clone();
    different.dedup();
    let most = match different.len() {
        0 | 1 => return Vec::new(),
        2 => 2,
        3 | 4 => 3,
        5..=7 => 4,
        _ => 5,
    };
    let (min, max) = (values[0], values[values.len() - 1]);
    let mut round = Vec::new();
    let top = (max - min).log10().floor() as i32;
    for step in [5.0, 2.0, 1.0, 0.5, 0.2, 0.1].map(|s| s * 10f64.powi(top)) {
        if !(step.is_finite() && step > 0.0) {
            continue;
        }
        let lo = (min / step).floor() as i64;
        let hi = (max / step).ceil() as i64;
        if lo <= hi && hi.saturating_sub(lo) <= 1000 {
            round.extend((lo..=hi).map(|i| i as f64 * step));
        }
    }
    // Where most numbers are small and a few are huge, the limits have to be small as well.
    let top = min.abs().max(max.abs()).log10().floor() as i32;
    for e in top - 9..=top {
        round.extend([1.0, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0].iter().flat_map(|m| [m * 10f64.powi(e), -m * 10f64.powi(e)]));
    }
    round.iter_mut().for_each(|v| *v = clean(*v));
    // What is far below the smallest step is near a multiple of it too: near zero.
    let can_be_written = |v: f64| ((v / least).round() * least - v).abs() < least * 1e-6 && (v == 0.0 || (v / least).round() != 0.0);
    round.retain(|v| *v > min && *v <= max && can_be_written(*v));
    round.sort_by(f64::total_cmp);
    round.dedup();
    // Nothing round lies between them: the numbers themselves are the limits.
    if round.is_empty() {
        round = different[1..].to_vec();
    }
    let under: Vec<usize> = round.iter().map(|l| values.partition_point(|v| v < l)).collect();
    (2..=most).rev().find_map(|count| split(&round, &under, values.len(), count)).unwrap_or_default()
}

/// The best `count - 1` of the round numbers. `under` is how many values lie below each.
fn split(round: &[f64], under: &[usize], n: usize, count: usize) -> Option<Vec<f64>> {
    let ideal = n as f64 / count as f64;
    let uneven = |many: usize| (many as f64 / ideal - 1.0).powi(2);
    // The cheapest way to have the limit number `i` at round number `j`, and where the one before it is.
    let mut ways: Vec<Vec<(f64, usize)>> = vec![under.iter().zip(round).map(|(u, v)| if *u > 0 { (uneven(*u) + odd(*v), 0) } else { (f64::INFINITY, 0) }).collect()];
    for i in 1..count - 1 {
        let next = (0..round.len()).map(|j| {
            let before = (0..j).filter(|k| under[*k] < under[j]).map(|k| (ways[i - 1][k].0 + uneven(under[j] - under[k]) + odd(round[j]), k));
            before.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f64::INFINITY, 0))
        });
        ways.push(next.collect());
    }
    let last = &ways[count - 2];
    let (cost, mut at) = (0..round.len()).filter(|j| under[*j] < n).map(|j| (last[j].0 + uneven(n - under[j]), j)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    if !cost.is_finite() {
        return None;
    }
    let mut out = Vec::new();
    for i in (0..count - 1).rev() {
        out.push(round[at]);
        at = ways[i][at].1;
    }
    out.reverse();
    Some(out)
}

pub(crate) fn step(v: f64, limits: &[f64]) -> usize {
    limits.iter().filter(|l| v >= **l).count()
}

fn is_light(ground: u32) -> bool {
    lab(ground)[0] > 50.0
}

/// The first color between `from` and `to`, and then on to `end`, that is as light as asked.
fn as_light_as(l: f64, [from, to, end]: [u32; 3]) -> u32 {
    let way = (0..=100).map(|p| mix(from, to, p)).chain((1..=100).map(|p| mix(to, end, p)));
    way.min_by(|a, b| (lab(*a)[0] - l).abs().total_cmp(&(lab(*b)[0] - l).abs())).unwrap_or(to)
}

/// `count` steps of one color, the smallest number nearest to the slide: on a dark one the largest is the brightest.
/// `calm` is for what stands back behind something highlighted.
pub(crate) fn ramp(rgb: u32, ground: u32, count: usize, calm: bool) -> Vec<u32> {
    let l = lab(ground)[0];
    let (first, last, end) = match (is_light(ground), calm) {
        (true, false) => (l - 14.0, (l - 54.0).clamp(10.0, 34.0), 0),
        (true, true) => (l - 13.0, l - 42.0, 0),
        (false, false) => (l + 21.0, (l + 60.0).clamp(88.0, 96.0), 0xFFFFFF),
        (false, true) => (l + 18.0, l + 46.0, 0xFFFFFF),
    };
    let at = |i: usize| match count {
        1 => 0.75,
        2 => 0.25 + 0.5 * i as f64,
        _ => i as f64 / (count - 1) as f64,
    };
    (0..count).map(|i| as_light_as(first + (last - first) * at(i), [ground, rgb, end])).collect()
}

/// What has no number: paler than the lowest step, and without color.
pub(crate) fn gray(model: &SequenceChartModel) -> u32 {
    let ground = model.ground();
    let l = lab(ground)[0];
    let ink = readable_on(model.style().ink, ground);
    as_light_as(if is_light(ground) { l - 6.0 } else { l + 10.0 }, [ground, ink, ink])
}

/// One color for each word, all from the look. None of them could be taken for the gray.
// lean: from the ninth word on colors come twice; ask for fewer words in the sheet when somebody has so many.
pub(crate) fn groups(model: &SequenceChartModel, count: usize) -> Vec<u32> {
    let none = lab(gray(model));
    let usable: Vec<u32> = model.style().series.iter().copied().filter(|rgb| apart(lab(*rgb), none) > 12.0).collect();
    (0..count).map(|i| usable.get(i % usable.len().max(1)).copied().unwrap_or(model.style().accent)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{contrast_ratio, text_on};
    use crate::sequence::SequenceChartKind;
    use crate::style::Look;
    use cc_ooxml::persistence::RectPtBaseline;

    #[test]
    fn limits_are_round_and_no_color_is_empty() {
        let europe = [50.0, 46.0, 10.0, 15.0, 19.0, 23.0, 60.0, 24.0, 49.0, 40.0, 46.0, 20.0, 17.0, 79.0, 33.0, 18.0, 20.0, 115.0, 30.0, 52.0, 75.0, 16.0, 23.0, 13.0, 19.0, 26.0, 30.0, 52.0, 82.0, 42.0];
        let cases: [(&str, Vec<f64>, f64); 12] = [
            ("europe", europe.to_vec(), 1.0),
            ("skewed", (0..60).map(|i| (1.17f64.powi(i) * 10.0).round() / 10.0).collect(), 0.1),
            ("below zero", (-12..20).map(f64::from).collect(), 1.0),
            ("all below zero", (-40..-3).map(f64::from).collect(), 1.0),
            ("close together", (0..12).map(|i| 1000.0 + f64::from(i)).collect(), 1.0),
            ("huge", (1..40).map(|i| f64::from(i) * 7.3e11).collect(), 1.0),
            ("small", (1..40).map(|i| (f64::from(i) * 12.0).round() / 1e4).collect(), 1e-4),
            ("two", vec![3.0, 3.0, 900.0], 1.0),
            ("nearly all the same", [vec![5.0; 30], vec![6.0, 7.0, 8.0]].concat(), 1.0),
            ("neighbors", vec![17.0, 18.0], 1.0),
            ("one far off", [vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], vec![1e9]].concat(), 1.0),
            ("three", vec![0.0, 0.1, 0.2], 0.1),
        ];
        for (what, values, least) in cases {
            let l = limits(&values, least);
            assert!((1..=4).contains(&l.len()), "{what}: {l:?}");
            assert!(l.windows(2).all(|w| w[0] < w[1]), "{what}: {l:?}");
            for k in 0..=l.len() {
                assert!(values.iter().any(|v| step(*v, &l) == k), "{what}: step {k} of {l:?} is empty");
            }
            assert!(l.iter().all(|v| ((v / least).round() * least - v).abs() < least * 1e-6), "{what}: {l:?}");
            let most = (0..=l.len()).map(|k| values.iter().filter(|v| step(**v, &l) == k).count()).max().unwrap();
            assert!(most * 2 <= values.len() || ["two", "nearly all the same", "neighbors"].contains(&what), "{what}: {l:?} puts {most} of {} together", values.len());
            assert!(l.iter().map(|v| odd(*v)).sum::<f64>() <= 1.5 || what == "close together", "{what}: {l:?}");
        }
        assert_eq!(limits(&europe, 1.0).len(), 4);
        assert_eq!(limits(&[0.0, 0.0, 0.0, 1.0, 1.0, 45.0], 1.0).first(), Some(&1.0), "nothing between two numbers the map can write");
        assert!(limits(&[], 1.0).is_empty() && limits(&[7.0], 1.0).is_empty() && limits(&[7.0; 9], 1.0).is_empty());
    }

    #[test]
    fn steps_are_clearly_apart_and_words_on_them_can_be_read_in_every_look() {
        let bounds = RectPtBaseline { left: 0.0, top: 0.0, width: 400.0, height: 300.0 };
        for look in Look::ALL {
            for ground in [None, Some(0xFFFFFF), Some(0x15181D), Some(0x0B2A6B), Some(0xEADFC8)] {
                let mut m = SequenceChartModel::new("m", SequenceChartKind::Map, bounds);
                (m.look, m.ground_rgb) = (Some(look), ground);
                let (ground, none) = (m.ground(), gray(&m));
                for count in 2..=5 {
                    let steps = ramp(readable_on(m.style().accent, ground), ground, count, false);
                    let from_slide: Vec<f64> = steps.iter().map(|s| contrast_ratio(*s, ground)).collect();
                    assert!(from_slide.windows(2).all(|w| w[0] < w[1]), "{look:?} on {ground:06X}: {steps:06X?}");
                    for pair in [none].iter().chain(&steps).copied().collect::<Vec<_>>().windows(2) {
                        let far = apart(lab(pair[0]), lab(pair[1]));
                        assert!(far > 6.0, "{look:?} on {ground:06X}: {:06X} and {:06X} are {far:.1} apart", pair[0], pair[1]);
                    }
                    for rgb in steps.iter().chain([&none]) {
                        assert!(contrast_ratio(*rgb, text_on(*rgb)) >= 4.5, "{look:?}: {rgb:06X}");
                    }
                }
                assert!(contrast_ratio(none, ground) > 1.1, "{look:?}: {none:06X} is not seen on {ground:06X}");
            }
        }
    }

    #[test]
    fn limits_does_not_oom_on_tiny_or_extreme_spans() {
        assert_eq!(limits(&[0.0, 5e-324], 1.0), vec![5e-324]);
        let tiny = limits(&[1e-323, 2e-323], 1e-323);
        assert!(tiny.len() <= 1);
        let huge = limits(&[-1e308, 1e308], 1.0);
        assert!(huge.len() <= 1);
    }
}
