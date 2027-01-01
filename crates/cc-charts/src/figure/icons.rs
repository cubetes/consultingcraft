//! The icons for the parts of a figure, for its middle and for the panel, and the colors they can have.

use super::draw::on;
use super::icon_set::ICONS;
use super::{Outline, Point, Role, Spot, State, Tint};
use crate::palette::{contrast_ratio, readable_on};
use crate::style::Style;
use serde::Serialize;

/// An icon as the panel draws it: one closed path in coordinates from -1 to 1, y pointing down.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IconPicture {
    pub id: &'static str,
    pub name: &'static str,
    /// Other words that find it in the search.
    pub words: &'static str,
    /// Two handles and the end of every step. The first one is the start.
    pub steps: Vec<[f32; 6]>,
}

pub(super) fn ids() -> impl Iterator<Item = &'static str> {
    ICONS.iter().map(|icon| icon.id)
}

pub(super) fn names() -> Vec<String> {
    ICONS.iter().map(|icon| icon.name.to_string()).collect()
}

pub(super) fn position(id: &str) -> Option<usize> {
    ids().position(|known| known == id)
}

impl IconPicture {
    /// The whole set.
    pub fn all() -> Vec<IconPicture> {
        ICONS
            .iter()
            .map(|icon| IconPicture {
                id: icon.id,
                name: icon.name,
                words: icon.words,
                steps: icon.steps.to_vec(),
            })
            .collect()
    }
}

/// One shape: `radius` is half the size of the icon.
pub(super) fn icon(
    which: usize,
    name: String,
    row: Option<usize>,
    center: Point,
    radius: f64,
    rgb: u32,
) -> Spot {
    let at = |x: f32, y: f32| {
        (
            center.0 + f64::from(x) * radius,
            center.1 + f64::from(y) * radius,
        )
    };
    let steps = ICONS[which % ICONS.len()]
        .steps
        .iter()
        .map(|s| [at(s[0], s[1]), at(s[2], s[3]), at(s[4], s[5])])
        .collect();
    Spot {
        name,
        row,
        role: Role::Icon,
        own: rgb,
        state: State::Usual,
        outline: Outline::Path {
            steps,
            is_closed: true,
        },
        fill: Some(rgb),
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    }
}

pub(super) fn chroma(rgb: u32) -> u32 {
    let c = [rgb >> 16 & 0xFF, rgb >> 8 & 0xFF, rgb & 0xFF];
    c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0)
}

/// How many colors of the theme are offered for the icons.
const COLORS: usize = 6;
/// Automatic, white and dark, then the colors.
pub(super) const MOST_TINTS: i32 = 3 + COLORS as i32;

pub(super) fn tints(style: &Style) -> Vec<Tint> {
    let tint = |name: &str, rgb| Tint {
        name: name.into(),
        rgb,
    };
    // The words of a dark theme are light.
    let dark = if contrast_ratio(style.ink, 0) < contrast_ratio(style.ground, 0) {
        style.ink
    } else {
        style.ground
    };
    let mut out = vec![
        tint("Automatic", None),
        tint("White", Some(0xFFFFFF)),
        tint("Dark", Some(dark)),
    ];
    let mut colors: Vec<u32> = Vec::new();
    for &rgb in &style.series {
        if chroma(rgb) >= 40 && !colors.contains(&rgb) && colors.len() < COLORS {
            colors.push(rgb);
        }
    }
    out.extend(colors.into_iter().enumerate().map(|(i, rgb)| Tint {
        name: format!("Color {}", i + 1),
        rgb: Some(rgb),
    }));
    out
}

/// The color of an icon on `under`: what was picked, made readable where it is not. Never less than 3 to 1.
pub(super) fn color(picked: i32, style: &Style, under: u32) -> u32 {
    let reads = |rgb: u32| contrast_ratio(rgb, under) >= 3.0;
    let Some(rgb) = usize::try_from(picked)
        .ok()
        .and_then(|i| tints(style).get(i)?.rgb)
    else {
        return on(under);
    };
    let other = match picked {
        1 => style.ink,
        2 => 0xFFFFFF,
        _ => readable_on(rgb, under),
    };
    [rgb, other]
        .into_iter()
        .find(|&c| reads(c))
        .unwrap_or_else(|| on(under))
}
