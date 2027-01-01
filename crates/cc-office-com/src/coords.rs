use serde::{Deserialize, Serialize};

pub const POINTS_PER_INCH: f64 = 72.0;
pub const DEFAULT_LOGICAL_DPI: f64 = 96.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectPt {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl RectPt {
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    pub fn contains(&self, x_pt: f64, y_pt: f64) -> bool {
        x_pt >= self.left && x_pt <= self.right() && y_pt >= self.top && y_pt <= self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectPx {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectPx {
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SlideTransform {
    pub slide_origin_screen_px: (f64, f64),
    pub scale_px_per_pt: f64,
    pub slide_size_pt: (f64, f64),
    pub dpi_scale: f64,
    pub active_slide_id: u32,
}

impl SlideTransform {
    pub fn from_two_anchor_points(
        p0_screen_px: (f64, f64),
        p1_screen_px: (f64, f64),
        slide_size_pt: (f64, f64),
        dpi_scale: f64,
        active_slide_id: u32,
    ) -> Option<Self> {
        let (slide_w, slide_h) = slide_size_pt;
        if slide_w <= 0.0 || slide_h <= 0.0 || dpi_scale <= 0.0 || !dpi_scale.is_finite() {
            return None;
        }
        let scale_x = (p1_screen_px.0 - p0_screen_px.0) / slide_w;
        let scale_y = (p1_screen_px.1 - p0_screen_px.1) / slide_h;
        if scale_x <= 0.0 || scale_y <= 0.0 || !scale_x.is_finite() || !scale_y.is_finite() {
            return None;
        }
        let scale_px_per_pt = (scale_x + scale_y) * 0.5;
        Some(Self {
            slide_origin_screen_px: p0_screen_px,
            scale_px_per_pt,
            slide_size_pt,
            dpi_scale,
            active_slide_id,
        })
    }

    pub fn from_zoom_and_dpi(
        slide_origin_screen_px: (f64, f64),
        zoom_percent: f64,
        dpi_scale: f64,
        slide_size_pt: (f64, f64),
        active_slide_id: u32,
    ) -> Self {
        Self::from_zoom_and_base_dpi(
            slide_origin_screen_px,
            zoom_percent,
            dpi_scale,
            DEFAULT_LOGICAL_DPI,
            slide_size_pt,
            active_slide_id,
        )
    }

    pub fn from_zoom_and_base_dpi(
        slide_origin_screen_px: (f64, f64),
        zoom_percent: f64,
        dpi_scale: f64,
        base_logical_dpi: f64,
        slide_size_pt: (f64, f64),
        active_slide_id: u32,
    ) -> Self {
        let scale_px_per_pt = (base_logical_dpi / POINTS_PER_INCH) * (zoom_percent / 100.0) * dpi_scale;
        Self {
            slide_origin_screen_px,
            scale_px_per_pt,
            slide_size_pt,
            dpi_scale,
            active_slide_id,
        }
    }

    pub fn slide_pt_to_screen_px(&self, x_pt: f64, y_pt: f64) -> (f64, f64) {
        (
            self.slide_origin_screen_px.0 + x_pt * self.scale_px_per_pt,
            self.slide_origin_screen_px.1 + y_pt * self.scale_px_per_pt,
        )
    }

    pub fn screen_px_to_slide_pt(&self, x_px: f64, y_px: f64) -> (f64, f64) {
        (
            (x_px - self.slide_origin_screen_px.0) / self.scale_px_per_pt,
            (y_px - self.slide_origin_screen_px.1) / self.scale_px_per_pt,
        )
    }

    pub fn slide_rect_to_screen_px(&self, rect: RectPt) -> RectPx {
        let (x, y) = self.slide_pt_to_screen_px(rect.left, rect.top);
        RectPx {
            x,
            y,
            width: rect.width * self.scale_px_per_pt,
            height: rect.height * self.scale_px_per_pt,
        }
    }

    pub fn screen_rect_to_slide_pt(&self, rect: RectPx) -> RectPt {
        let (left, top) = self.screen_px_to_slide_pt(rect.x, rect.y);
        RectPt {
            left,
            top,
            width: rect.width / self.scale_px_per_pt,
            height: rect.height / self.scale_px_per_pt,
        }
    }

    pub fn screen_px_to_window_px(
        &self,
        pt: (f64, f64),
        window_origin_screen_px: (f64, f64),
    ) -> (f64, f64) {
        (pt.0 - window_origin_screen_px.0, pt.1 - window_origin_screen_px.1)
    }

    pub fn window_px_to_screen_px(
        &self,
        pt: (f64, f64),
        window_origin_screen_px: (f64, f64),
    ) -> (f64, f64) {
        (pt.0 + window_origin_screen_px.0, pt.1 + window_origin_screen_px.1)
    }

    pub fn slide_pt_to_window_px(
        &self,
        x_pt: f64,
        y_pt: f64,
        window_origin_screen_px: (f64, f64),
    ) -> (f64, f64) {
        let screen = self.slide_pt_to_screen_px(x_pt, y_pt);
        self.screen_px_to_window_px(screen, window_origin_screen_px)
    }

    pub fn window_px_to_slide_pt(
        &self,
        x_win_px: f64,
        y_win_px: f64,
        window_origin_screen_px: (f64, f64),
    ) -> (f64, f64) {
        let screen = self.window_px_to_screen_px((x_win_px, y_win_px), window_origin_screen_px);
        self.screen_px_to_slide_pt(screen.0, screen.1)
    }

    pub fn screen_px_to_cocoa_pt(
        &self,
        pt: (f64, f64),
        primary_screen_height_pt: f64,
    ) -> (f64, f64) {
        let x_logical = pt.0 / self.dpi_scale;
        let y_logical = pt.1 / self.dpi_scale;
        (x_logical, primary_screen_height_pt - y_logical)
    }

    pub fn cocoa_pt_to_screen_px(
        &self,
        pt: (f64, f64),
        primary_screen_height_pt: f64,
    ) -> (f64, f64) {
        let x_logical = pt.0;
        let y_logical = primary_screen_height_pt - pt.1;
        (x_logical * self.dpi_scale, y_logical * self.dpi_scale)
    }

    pub fn slide_bounds_screen_px(&self) -> RectPx {
        self.slide_rect_to_screen_px(RectPt {
            left: 0.0,
            top: 0.0,
            width: self.slide_size_pt.0,
            height: self.slide_size_pt.1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "expected {a} ≈ {b} (diff={})", (a - b).abs());
    }

    #[test]
    fn round_trips_across_dpi_and_zoom_matrix() {
        let win_origin = (240.0, 180.0);
        let screen_h_pt = 1080.0;
        let sample_rect = RectPt {
            left: 72.5,
            top: 120.25,
            width: 310.75,
            height: 185.5,
        };

        for dpi in [1.0, 2.0] {
            for zoom in [50.0, 66.0, 100.0, 140.0, 150.0, 200.0] {
                let t = SlideTransform::from_zoom_and_dpi(
                    (412.0 * dpi, 290.0 * dpi),
                    zoom,
                    dpi,
                    (960.0, 540.0),
                    42,
                );
                let screen = t.slide_pt_to_screen_px(sample_rect.left, sample_rect.top);
                let back_pt = t.screen_px_to_slide_pt(screen.0, screen.1);
                approx_eq(back_pt.0, sample_rect.left);
                approx_eq(back_pt.1, sample_rect.top);

                let win_px = t.slide_pt_to_window_px(sample_rect.left, sample_rect.top, win_origin);
                let back_from_win = t.window_px_to_slide_pt(win_px.0, win_px.1, win_origin);
                approx_eq(back_from_win.0, sample_rect.left);
                approx_eq(back_from_win.1, sample_rect.top);

                let rect_px = t.slide_rect_to_screen_px(sample_rect);
                let rect_pt = t.screen_rect_to_slide_pt(rect_px);
                approx_eq(rect_pt.left, sample_rect.left);
                approx_eq(rect_pt.top, sample_rect.top);
                approx_eq(rect_pt.width, sample_rect.width);
                approx_eq(rect_pt.height, sample_rect.height);

                let cocoa = t.screen_px_to_cocoa_pt(screen, screen_h_pt);
                let back_screen = t.cocoa_pt_to_screen_px(cocoa, screen_h_pt);
                approx_eq(back_screen.0, screen.0);
                approx_eq(back_screen.1, screen.1);
            }
        }
    }

    #[test]
    fn two_anchor_calibration_matches_scrolled_zoomed_retina() {
        // 960x540 slide at 140% zoom on 2x Retina with scrolled origin
        let expected_scale = (96.0 / 72.0) * 1.4 * 2.0;
        let origin = (-120.0, 360.0);
        let p1 = (origin.0 + 960.0 * expected_scale, origin.1 + 540.0 * expected_scale);

        let t = SlideTransform::from_two_anchor_points(origin, p1, (960.0, 540.0), 2.0, 7).unwrap();
        approx_eq(t.scale_px_per_pt, expected_scale);
        let bounds = t.slide_bounds_screen_px();
        approx_eq(bounds.x, origin.0);
        approx_eq(bounds.y, origin.1);
        approx_eq(bounds.width, 960.0 * expected_scale);
        approx_eq(bounds.height, 540.0 * expected_scale);

        let center = t.slide_pt_to_screen_px(480.0, 270.0);
        approx_eq(center.0, (origin.0 + p1.0) * 0.5);
        approx_eq(center.1, (origin.1 + p1.1) * 0.5);
    }

    #[test]
    fn two_anchor_rejects_degenerate_inputs() {
        assert!(SlideTransform::from_two_anchor_points((0.0, 0.0), (100.0, 100.0), (0.0, 540.0), 2.0, 1).is_none());
        assert!(SlideTransform::from_two_anchor_points((100.0, 0.0), (100.0, 100.0), (960.0, 540.0), 2.0, 1).is_none());
        assert!(SlideTransform::from_two_anchor_points((0.0, 0.0), (100.0, -50.0), (960.0, 540.0), 2.0, 1).is_none());
        assert!(SlideTransform::from_two_anchor_points((0.0, 0.0), (100.0, 100.0), (960.0, 540.0), 0.0, 1).is_none());
    }
}
