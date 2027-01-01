use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub id: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    pub fn center_x(&self) -> f64 {
        self.left + self.width * 0.5
    }

    pub fn center_y(&self) -> f64 {
        self.top + self.height * 0.5
    }

    pub fn expanded(&self, pad: f64) -> Rect {
        Rect {
            id: self.id.clone(),
            left: self.left - pad,
            top: self.top - pad,
            width: (self.width + pad * 2.0).max(0.0),
            height: (self.height + pad * 2.0).max(0.0),
        }
    }

    pub fn contains_point(&self, x: f64, y: f64) -> bool {
        x > self.left && x < self.right() && y > self.top && y < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideOrientation {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapGuide {
    pub orientation: GuideOrientation,
    pub position: f64,
    pub start: f64,
    pub end: f64,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapResult {
    pub snapped: Rect,
    pub dx: f64,
    pub dy: f64,
    pub guides: Vec<SnapGuide>,
}

/// Computes magnetic snap adjustments and visible alignment guides for a moving shape
/// against sibling shapes, slide bounds/center, and optional slide margins.
pub fn compute_snap_guides(
    moving: &Rect,
    others: &[Rect],
    slide_bounds: &Rect,
    threshold_pt: f64,
) -> SnapResult {
    let thresh = threshold_pt.max(0.0);
    let mut best_dx: Option<(f64, SnapGuide)> = None;
    let mut best_dy: Option<(f64, SnapGuide)> = None;

    let mut try_x = |target_x: f64, candidate_x: f64, start: f64, end: f64, kind: &str| {
        let delta = target_x - candidate_x;
        let abs = delta.abs();
        if abs <= thresh && best_dx.as_ref().map_or(true, |(b, _)| abs < b.abs()) {
            best_dx = Some((
                delta,
                SnapGuide {
                    orientation: GuideOrientation::Vertical,
                    position: target_x,
                    start,
                    end,
                    kind: kind.to_string(),
                },
            ));
        }
    };

    let mut try_y = |target_y: f64, candidate_y: f64, start: f64, end: f64, kind: &str| {
        let delta = target_y - candidate_y;
        let abs = delta.abs();
        if abs <= thresh && best_dy.as_ref().map_or(true, |(b, _)| abs < b.abs()) {
            best_dy = Some((
                delta,
                SnapGuide {
                    orientation: GuideOrientation::Horizontal,
                    position: target_y,
                    start,
                    end,
                    kind: kind.to_string(),
                },
            ));
        }
    };

    let margin = crate::smartgrid::MARGIN;
    try_x(slide_bounds.center_x(), moving.center_x(), slide_bounds.top, slide_bounds.bottom(), "slide_center");
    try_y(slide_bounds.center_y(), moving.center_y(), slide_bounds.left, slide_bounds.right(), "slide_center");
    try_x(slide_bounds.left + margin, moving.left, slide_bounds.top, slide_bounds.bottom(), "slide_margin");
    try_x(slide_bounds.right() - margin, moving.right(), slide_bounds.top, slide_bounds.bottom(), "slide_margin");
    try_y(slide_bounds.top + margin, moving.top, slide_bounds.left, slide_bounds.right(), "slide_margin");
    try_y(slide_bounds.bottom() - margin, moving.bottom(), slide_bounds.left, slide_bounds.right(), "slide_margin");

    for other in others {
        if other.id == moving.id {
            continue;
        }
        let v_start = moving.top.min(other.top);
        let v_end = moving.bottom().max(other.bottom());
        try_x(other.left, moving.left, v_start, v_end, "edge_left");
        try_x(other.right(), moving.right(), v_start, v_end, "edge_right");
        try_x(other.left, moving.right(), v_start, v_end, "edge_abut");
        try_x(other.right(), moving.left, v_start, v_end, "edge_abut");
        try_x(other.center_x(), moving.center_x(), v_start, v_end, "center_x");

        let h_start = moving.left.min(other.left);
        let h_end = moving.right().max(other.right());
        try_y(other.top, moving.top, h_start, h_end, "edge_top");
        try_y(other.bottom(), moving.bottom(), h_start, h_end, "edge_bottom");
        try_y(other.top, moving.bottom(), h_start, h_end, "edge_abut");
        try_y(other.bottom(), moving.top, h_start, h_end, "edge_abut");
        try_y(other.center_y(), moving.center_y(), h_start, h_end, "center_y");
    }

    // Equal horizontal & vertical spacing suggestions between pairs of siblings
    if others.len() >= 2 {
        let mut by_x: Vec<&Rect> = others.iter().filter(|r| r.id != moving.id).collect();
        by_x.sort_by(|a, b| a.left.total_cmp(&b.left));
        for win in by_x.windows(2) {
            let gap = win[1].left - win[0].right();
            if gap > 2.0 {
                let y_start = moving.top.min(win[0].top).min(win[1].top);
                let y_end = moving.bottom().max(win[0].bottom()).max(win[1].bottom());
                try_x(win[1].right() + gap, moving.left, y_start, y_end, "equal_spacing");
                try_x(win[0].left - gap, moving.right(), y_start, y_end, "equal_spacing");
            }
        }
        let mut by_y: Vec<&Rect> = others.iter().filter(|r| r.id != moving.id).collect();
        by_y.sort_by(|a, b| a.top.total_cmp(&b.top));
        for win in by_y.windows(2) {
            let gap = win[1].top - win[0].bottom();
            if gap > 2.0 {
                let x_start = moving.left.min(win[0].left).min(win[1].left);
                let x_end = moving.right().max(win[0].right()).max(win[1].right());
                try_y(win[1].bottom() + gap, moving.top, x_start, x_end, "equal_spacing");
                try_y(win[0].top - gap, moving.bottom(), x_start, x_end, "equal_spacing");
            }
        }
    }

    let dx = best_dx.as_ref().map(|(d, _)| *d).unwrap_or(0.0);
    let dy = best_dy.as_ref().map(|(d, _)| *d).unwrap_or(0.0);
    let mut guides = Vec::new();
    if let Some((_, g)) = best_dx {
        guides.push(g);
    }
    if let Some((_, g)) = best_dy {
        guides.push(g);
    }

    SnapResult {
        snapped: Rect {
            id: moving.id.clone(),
            left: moving.left + dx,
            top: moving.top + dy,
            width: moving.width,
            height: moving.height,
        },
        dx,
        dy,
        guides,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResizeHandle {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
}

/// Resizes a shape via one of 8 drag handles with optional aspect-ratio lock.
pub fn compute_handle_resize(
    rect: &Rect,
    handle: ResizeHandle,
    delta_x: f64,
    delta_y: f64,
    lock_aspect: bool,
) -> Rect {
    let min_dim = 4.0;
    let mut left = rect.left;
    let mut top = rect.top;
    let mut width = rect.width.max(min_dim);
    let mut height = rect.height.max(min_dim);

    let moves_w = matches!(handle, ResizeHandle::W | ResizeHandle::Nw | ResizeHandle::Sw);
    let moves_e = matches!(handle, ResizeHandle::E | ResizeHandle::Ne | ResizeHandle::Se);
    let moves_n = matches!(handle, ResizeHandle::N | ResizeHandle::Nw | ResizeHandle::Ne);
    let moves_s = matches!(handle, ResizeHandle::S | ResizeHandle::Sw | ResizeHandle::Se);

    if moves_w {
        let new_w = (width - delta_x).max(min_dim);
        left += width - new_w;
        width = new_w;
    } else if moves_e {
        width = (width + delta_x).max(min_dim);
    }

    if moves_n {
        let new_h = (height - delta_y).max(min_dim);
        top += height - new_h;
        height = new_h;
    } else if moves_s {
        height = (height + delta_y).max(min_dim);
    }

    if lock_aspect && rect.width > 0.0 && rect.height > 0.0 {
        let aspect = rect.width / rect.height;
        if (moves_e || moves_w) && !(moves_n || moves_s) {
            let new_h = (width / aspect).max(min_dim);
            top = rect.center_y() - new_h * 0.5;
            height = new_h;
        } else if (moves_n || moves_s) && !(moves_e || moves_w) {
            let new_w = (height * aspect).max(min_dim);
            left = rect.center_x() - new_w * 0.5;
            width = new_w;
        } else {
            let sx = width / rect.width;
            let sy = height / rect.height;
            let s = if (sx - 1.0).abs() >= (sy - 1.0).abs() { sx } else { sy };
            let new_w = (rect.width * s).max(min_dim);
            let new_h = (rect.height * s).max(min_dim);
            if moves_w {
                left = rect.right() - new_w;
            }
            if moves_n {
                top = rect.bottom() - new_h;
            }
            width = new_w;
            height = new_h;
        }
    }

    Rect {
        id: rect.id.clone(),
        left,
        top,
        width,
        height,
    }
}

/// Scales a rect proportionally around a fixed anchor point.
pub fn scale_rect_proportional(rect: &Rect, factor: f64, anchor_x: f64, anchor_y: f64) -> Rect {
    let f = factor.max(0.05);
    Rect {
        id: rect.id.clone(),
        left: anchor_x + (rect.left - anchor_x) * f,
        top: anchor_y + (rect.top - anchor_y) * f,
        width: rect.width * f,
        height: rect.height * f,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_snaps_to_the_margin_of_the_title_and_of_the_grids() {
        let rect = |left, top| Rect { id: String::new(), left, top, width: 100.0, height: 60.0 };
        let slide = Rect { id: "slide".into(), left: 0.0, top: 0.0, width: 960.0, height: 540.0 };
        let snapped = |left, top| compute_snap_guides(&rect(left, top), &[], &slide, 6.0).snapped;
        assert_eq!((snapped(41.0, 47.0).left, snapped(41.0, 47.0).top), (44.0, 44.0));
        assert_eq!((snapped(819.0, 433.0).left, snapped(819.0, 433.0).top), (816.0, 436.0));
    }
}
