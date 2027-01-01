//! Where values and categories land on the slide, including a broken value axis.

use cc_ooxml::persistence::RectPtBaseline;
use serde::{Deserialize, Serialize};

/// A stretch of the value axis drawn at `keep` of its real length.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BreakSpan {
    pub lo: f64,
    pub hi: f64,
    pub keep: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub brk: Option<BreakSpan>,
}

impl Scale {
    /// Keeps the part of `brk` that lies on the axis, if any.
    pub fn new(min: f64, max: f64, brk: Option<BreakSpan>) -> Self {
        let brk = brk
            .map(|b| BreakSpan { lo: b.lo.max(min), hi: b.hi.min(max), keep: b.keep.clamp(0.01, 1.0) })
            .filter(|b| b.hi - b.lo > 1e-9);
        Self { min, max, brk }
    }

    fn squeeze(&self, v: f64) -> f64 {
        match self.brk {
            Some(b) if v >= b.hi => v - (b.hi - b.lo) * (1.0 - b.keep),
            Some(b) if v > b.lo => b.lo + (v - b.lo) * b.keep,
            _ => v,
        }
    }

    fn span(&self) -> f64 {
        (self.squeeze(self.max) - self.squeeze(self.min)).max(1e-9)
    }

    /// 0 at the start of the axis, 1 at its end.
    pub fn frac(&self, v: f64) -> f64 {
        (self.squeeze(v) - self.squeeze(self.min)) / self.span()
    }

    /// The value drawn at `frac`; the reverse of [`Scale::frac`].
    pub fn value(&self, frac: f64) -> f64 {
        let s = self.squeeze(self.min) + frac * self.span();
        match self.brk {
            Some(b) if s > b.lo => {
                if s >= b.lo + (b.hi - b.lo) * b.keep {
                    s + (b.hi - b.lo) * (1.0 - b.keep)
                } else {
                    b.lo + (s - b.lo) / b.keep
                }
            }
            _ => s,
        }
    }

    /// The `keep` that draws the break `band_pt` tall on an axis of `axis_pt`.
    pub fn keep_for_band(&self, band_pt: f64, axis_pt: f64) -> Option<f64> {
        if !(axis_pt.is_finite() && axis_pt > 0.0) {
            return None;
        }
        let b = self.brk?;
        let gap = b.hi - b.lo;
        let rest = (self.max - self.min) - gap;
        let band = band_pt.clamp(0.0, axis_pt * 0.9);
        Some((band * rest / (gap * (axis_pt - band))).clamp(0.01, 1.0))
    }
}

/// "Along" is the direction of the categories, "across" that of the values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub plot: RectPtBaseline,
    pub is_h: bool,
    pub scale: Scale,
    /// `(start, length)` of every category along the category axis.
    pub slots: Vec<(f64, f64)>,
    /// A reversed chart is drawn normally and then turned over along its values: `y` of columns, `x` of bars, becomes
    /// `mirror` minus it.
    pub mirror: Option<f64>,
    /// How much larger the chart is on the slide than in the numbers here.
    pub zoom: f64,
}

impl Geometry {
    /// Slide position of a value: x for bars, y for columns.
    pub fn pos(&self, v: f64) -> f64 {
        let f = self.scale.frac(v);
        if self.is_h {
            self.plot.left + f * self.plot.width
        } else {
            self.plot.top + self.plot.height - f * self.plot.height
        }
    }

    /// The same as drawn: larger, and turned over.
    pub fn on_slide(&self, v: f64) -> f64 {
        let across = self.pos(v);
        self.mirror.map_or(across, |m| m - across) * self.zoom
    }

    pub fn point(&self, along: f64, across: f64) -> (f64, f64) {
        if self.is_h {
            (across, along)
        } else {
            (along, across)
        }
    }

    /// Moves `by` points towards the high end of the values: right for bars, up for columns.
    pub fn out(&self, across: f64, by: f64) -> f64 {
        if self.is_h {
            across + by
        } else {
            across - by
        }
    }

    pub fn along_range(&self) -> (f64, f64) {
        if self.is_h {
            (self.plot.top, self.plot.top + self.plot.height)
        } else {
            (self.plot.left, self.plot.left + self.plot.width)
        }
    }

    pub fn axis_len(&self) -> f64 {
        if self.is_h {
            self.plot.width
        } else {
            self.plot.height
        }
    }

    /// `(along, across)` of a point on the slide, as drawn.
    pub fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = (x / self.zoom, y / self.zoom);
        let (along, across) = if self.is_h { (y, x) } else { (x, y) };
        (along, self.mirror.map_or(across, |m| m - across))
    }

    pub fn value_at(&self, x: f64, y: f64) -> f64 {
        self.value_across(self.local(x, y).1)
    }

    /// The reverse of [`Geometry::pos`], held inside the axis.
    pub fn value_across(&self, across: f64) -> f64 {
        let frac = if self.is_h {
            (across - self.plot.left) / self.plot.width
        } else {
            (self.plot.top + self.plot.height - across) / self.plot.height
        };
        self.scale.value(frac.clamp(0.0, 1.0))
    }

    /// The category nearest to a point on the slide.
    pub fn slot_at(&self, x: f64, y: f64) -> usize {
        let along = self.local(x, y).0;
        let away = |&(start, len): &(f64, f64)| (start + len * 0.5 - along).abs() - len * 0.5;
        (0..self.slots.len()).min_by(|&a, &b| away(&self.slots[a]).total_cmp(&away(&self.slots[b]))).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn broken() -> Scale {
        Scale::new(0.0, 1000.0, Some(BreakSpan { lo: 200.0, hi: 800.0, keep: 0.1 }))
    }

    #[test]
    fn axis_break_shrinks_only_the_broken_stretch() {
        let s = broken();
        // 200 below, 60 left of the 600 in the break, 200 above.
        assert!((s.frac(200.0) - 200.0 / 460.0).abs() < 1e-12);
        assert!((s.frac(800.0) - 260.0 / 460.0).abs() < 1e-12);
        assert!((s.frac(0.0), s.frac(1000.0)) == (0.0, 1.0));
        // Outside the break equal values keep equal lengths.
        assert!(((s.frac(100.0) - s.frac(0.0)) - (s.frac(950.0) - s.frac(850.0))).abs() < 1e-12);
    }

    #[test]
    fn a_point_on_a_broken_axis_reads_back_as_its_value() {
        for s in [broken(), Scale::new(-50.0, 150.0, None), Scale::new(-50.0, 150.0, Some(BreakSpan { lo: 10.0, hi: 90.0, keep: 0.25 }))] {
            for i in 0..=40 {
                let v = s.min + (s.max - s.min) * i as f64 / 40.0;
                assert!((s.value(s.frac(v)) - v).abs() < 1e-9, "{v} on {s:?}");
            }
        }
    }

    #[test]
    fn dragging_the_break_wider_gives_the_asked_height() {
        let s = broken();
        for band in [6.0, 20.0, 60.0] {
            let keep = s.keep_for_band(band, 280.0).unwrap();
            let t = Scale::new(s.min, s.max, Some(BreakSpan { keep, ..s.brk.unwrap() }));
            assert!(((t.frac(800.0) - t.frac(200.0)) * 280.0 - band).abs() < 1e-9);
        }
    }

    #[test]
    fn a_break_outside_the_axis_is_ignored() {
        assert_eq!(Scale::new(0.0, 100.0, Some(BreakSpan { lo: 300.0, hi: 800.0, keep: 0.1 })).brk, None);
    }

    #[test]
    fn a_point_finds_its_category_also_in_bars_and_narrow_columns() {
        let plot = RectPtBaseline { left: 10.0, top: 20.0, width: 100.0, height: 50.0 };
        let scale = Scale::new(0.0, 10.0, None);
        let cols = Geometry { plot, is_h: false, scale, slots: vec![(10.0, 90.0), (100.0, 4.0), (104.0, 6.0)], mirror: None, zoom: 1.0 };
        assert_eq!([12.0, 99.0, 102.0, 109.0, 500.0].map(|x| cols.slot_at(x, 30.0)), [0, 0, 1, 2, 2]);
        assert!((cols.value_at(50.0, 45.0) - 5.0).abs() < 1e-9);
        let bars = Geometry { plot, is_h: true, scale, slots: vec![(20.0, 25.0), (45.0, 25.0)], mirror: None, zoom: 1.0 };
        assert_eq!((bars.slot_at(60.0, 30.0), bars.slot_at(60.0, 60.0)), (0, 1));
        assert!((bars.value_at(60.0, 30.0) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn keep_for_band_rejects_non_positive_or_non_finite_axis() {
        let s = broken();
        for bad_axis in [0.0, -10.0, f64::NAN, f64::INFINITY] {
            assert_eq!(s.keep_for_band(10.0, bad_axis), None);
        }
    }
}
