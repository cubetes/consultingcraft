use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckboxState {
    Empty,
    Checked,
    Cross,
}

impl CheckboxState {
    pub fn mark(self) -> &'static str {
        match self {
            Self::Empty => "",
            Self::Checked => "✓",
            Self::Cross => "✗",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IndicatorState {
    HarveyBall { filled: u8, segments: u8 },
    Checkbox { state: CheckboxState },
}

pub fn clamp_segments(segments: u8) -> u8 {
    segments.clamp(2, 12)
}

impl IndicatorState {
    pub fn harvey(filled: u8, segments: u8) -> Self {
        let seg = clamp_segments(segments);
        Self::HarveyBall {
            filled: filled.min(seg),
            segments: seg,
        }
    }

    pub fn cycle(&self) -> Self {
        match *self {
            IndicatorState::HarveyBall { filled, segments } => {
                let seg = clamp_segments(segments);
                let next = (filled % (seg + 1) + 1) % (seg + 1);
                IndicatorState::HarveyBall { filled: next, segments: seg }
            }
            IndicatorState::Checkbox { state } => {
                let next = match state {
                    CheckboxState::Empty => CheckboxState::Checked,
                    CheckboxState::Checked => CheckboxState::Cross,
                    CheckboxState::Cross => CheckboxState::Empty,
                };
                IndicatorState::Checkbox { state: next }
            }
        }
    }

    /// Converts a Harvey Ball <-> Checkbox in place while preserving semantic status.
    pub fn swap_type(&self, target_segments: u8) -> Self {
        let seg = clamp_segments(target_segments);
        match *self {
            IndicatorState::HarveyBall { filled, segments } => {
                let ratio = filled as f64 / clamp_segments(segments) as f64;
                let state = if ratio >= 0.75 {
                    CheckboxState::Checked
                } else if ratio > 0.0 {
                    CheckboxState::Empty
                } else {
                    CheckboxState::Cross
                };
                IndicatorState::Checkbox { state }
            }
            IndicatorState::Checkbox { state } => {
                let filled = match state {
                    CheckboxState::Checked => seg,
                    CheckboxState::Empty => seg / 2,
                    CheckboxState::Cross => 0,
                };
                IndicatorState::HarveyBall { filled, segments: seg }
            }
        }
    }

    /// The same share of the ball filled, cut into another number of parts. A checkbox stays as it is.
    pub fn with_segments(&self, segments: u8) -> Self {
        match *self {
            IndicatorState::HarveyBall { filled, segments: old } => {
                let share = f64::from(filled) / f64::from(clamp_segments(old));
                Self::harvey((share * f64::from(clamp_segments(segments))).round() as u8, segments)
            }
            IndicatorState::Checkbox { .. } => self.clone(),
        }
    }

    /// Encodes the tag value stored on PowerPoint shapes (`"filled/segments"` for Harvey Balls).
    pub fn to_tag_value(&self) -> String {
        match *self {
            IndicatorState::HarveyBall { filled, segments } => {
                format!("{}/{}", filled.min(clamp_segments(segments)), clamp_segments(segments))
            }
            IndicatorState::Checkbox { state } => match state {
                CheckboxState::Empty => "empty".to_string(),
                CheckboxState::Checked => "checked".to_string(),
                CheckboxState::Cross => "cross".to_string(),
            },
        }
    }

    /// Parses either legacy `"0".."4"` or `"filled/segments"` Harvey Ball tag values.
    pub fn parse_harvey_tag(raw: &str) -> Self {
        if let Some((f, s)) = raw.trim().split_once('/') {
            let seg = s.trim().parse::<u8>().unwrap_or(4);
            let fil = f.trim().parse::<u8>().unwrap_or(0);
            return Self::harvey(fil, seg);
        }
        let fil = raw.trim().parse::<u8>().unwrap_or(0).min(4);
        Self::harvey(fil, 4)
    }
}

/// Generates an SVG path string (`d="..."`) for the filled wedge of a Harvey Ball
/// centered at `(cx, cy)` with radius `r`.
pub fn harvey_wedge_svg_path(cx: f64, cy: f64, r: f64, filled: u8, segments: u8) -> String {
    let seg = clamp_segments(segments);
    let fil = filled.min(seg);
    if fil == 0 {
        return String::new();
    }
    if fil >= seg {
        return format!(
            "M {cx:.3} {top:.3} A {r:.3} {r:.3} 0 1 1 {cx:.3} {bot:.3} A {r:.3} {r:.3} 0 1 1 {cx:.3} {top:.3} Z",
            top = cy - r,
            bot = cy + r,
        );
    }
    let frac = fil as f64 / seg as f64;
    let start_angle = -PI * 0.5;
    let end_angle = start_angle + frac * 2.0 * PI;
    let x1 = cx + r * start_angle.cos();
    let y1 = cy + r * start_angle.sin();
    let x2 = cx + r * end_angle.cos();
    let y2 = cy + r * end_angle.sin();
    let large_arc = if frac > 0.5 { 1 } else { 0 };
    format!(
        "M {cx:.3} {cy:.3} L {x1:.3} {y1:.3} A {r:.3} {r:.3} 0 {large_arc} 1 {x2:.3} {y2:.3} Z"
    )
}
