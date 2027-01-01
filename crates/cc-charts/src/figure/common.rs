//! What the families share: the usual choices, the texts of a cell, and the colors of parts.

use super::draw::hues;
use super::icons;
use super::{Choice, Colors, Control, Figure, Outline, Paragraph, Role, Source, Spot, State};
use crate::palette::{contrast_ratio, readable_on};
use crate::style::mix;
use std::borrow::Cow;

pub(super) fn pick(
    id: &'static str,
    label: impl Into<Cow<'static, str>>,
    options: &[&str],
    value: i32,
) -> Choice {
    let options = options.iter().map(|s| s.to_string()).collect();
    Choice {
        id,
        label: label.into(),
        control: Control::Pick { options, value },
    }
}

/// None, or one of these.
pub(super) fn one_of(
    id: &'static str,
    label: impl Into<Cow<'static, str>>,
    names: impl IntoIterator<Item = String>,
    value: i32,
) -> Choice {
    let options = std::iter::once("None".to_string()).chain(names).collect();
    Choice {
        id,
        label: label.into(),
        control: Control::Menu { options, value },
    }
}

/// None, or one of the parts.
pub(super) fn one_part(
    f: &Figure,
    id: &'static str,
    label: impl Into<Cow<'static, str>>,
) -> Choice {
    let names = f.parts().into_iter().enumerate();
    let names = names.map(|(n, row)| name_or(f, row, 0, format!("Part {}", n + 1)));
    one_of(id, label, names, f.choice(id, 0))
}

/// What a cell says on one line, or what stands for it when it is empty.
pub(super) fn name_or(f: &Figure, row: usize, column: usize, otherwise: String) -> String {
    Some(f.cell(row, column).replace('\n', " "))
        .filter(|s| !s.is_empty())
        .unwrap_or(otherwise)
}

pub(super) fn words(f: &Figure, id: &'static str, label: impl Into<Cow<'static, str>>) -> Choice {
    let value = f.words(id).to_string();
    Choice {
        id,
        label: label.into(),
        control: Control::Words { value },
    }
}

pub(super) fn icon_menu(f: &Figure) -> Choice {
    Choice {
        id: "icon",
        label: "Icon".into(),
        control: Control::Menu {
            options: icons::names(),
            value: f.choice("icon", 0),
        },
    }
}

pub(super) fn icon_color(f: &Figure, colors: Colors) -> Choice {
    Choice {
        id: "icon_color",
        label: "Icon color".into(),
        control: Control::Colors {
            options: icons::tints(colors.style),
            value: f.choice("icon_color", 0),
        },
    }
}

/// The icon of each of these rows, where icons are on and it has one.
pub(super) fn pictured(f: &Figure, rows: &[usize]) -> Vec<Option<usize>> {
    let is_on = f.choice("icons", 0) == 1;
    let icon = |&row: &usize| f.rows[row].icon.as_deref().and_then(icons::position);
    rows.iter().map(|r| icon(r).filter(|_| is_on)).collect()
}

/// One paragraph for every line of a cell.
pub(super) fn paragraphs(
    f: &Figure,
    row: usize,
    column: usize,
    size_pt: f64,
    rgb: u32,
) -> Vec<Paragraph> {
    let lines = f.cell(row, column).split('\n').map(str::trim);
    lines
        .filter(|line| !line.is_empty())
        .map(|line| Paragraph {
            text: line.into(),
            size_pt,
            rgb,
            is_strong: column == f.family.kind().name_column,
            source: Some(Source::Cell(row, column)),
        })
        .collect()
}

pub(super) fn filled(name: String, row: Option<usize>, outline: Outline, fill: u32) -> Spot {
    Spot {
        name,
        row,
        role: Role::Part,
        own: fill,
        state: State::Usual,
        outline,
        fill: Some(fill),
        line: None,
        turn: 0.0,
        joint: None,
        gradient: None,
        text: None,
    }
}

/// Beside the highlighted part the others are set back. Headings and open places stay as they are.
pub(super) fn mark_part(f: &Figure, spots: &mut [Spot], chosen: Option<usize>) {
    let Some(chosen) = chosen else { return };
    for spot in spots {
        let is_part = spot.row.is_some_and(|row| f.rows[row].level == 0);
        if is_part && spot.state != State::Empty {
            spot.state = if spot.row == Some(chosen) {
                State::Marked
            } else {
                State::Back
            };
        }
    }
}

/// The colors of a figure on its slide.
pub(super) struct Paint {
    pub ground: u32,
    pub ink: u32,
    pub is_light: bool,
}

impl Paint {
    pub fn new(colors: Colors) -> Paint {
        let ground = colors.ground;
        Paint {
            ground,
            ink: readable_on(colors.style.ink, ground),
            is_light: contrast_ratio(ground, 0) >= contrast_ratio(ground, 0xFFFFFF),
        }
    }

    /// The full color: deep enough for white text on a light slide.
    pub fn deep(&self, hue: u32) -> u32 {
        if self.is_light {
            readable_on(hue, 0xFFFFFF)
        } else {
            hue
        }
    }

    pub fn tint(&self, hue: u32) -> u32 {
        let share = if self.is_light { 16 } else { 28 };
        mix(self.deep(hue), self.ground, share)
    }

    /// The part that is highlighted is full, the others are pale.
    pub fn part(&self, hue: u32, row: usize, chosen: Option<usize>) -> u32 {
        match chosen {
            Some(c) if c == row => self.deep(hue),
            Some(_) => mix(self.deep(hue), self.ground, 80),
            None => self.tint(hue),
        }
    }
}

/// The one hue of a figure, deep enough for white text on a light slide.
pub(super) fn deep(colors: Colors) -> u32 {
    Paint::new(colors).deep(hues(colors.style, colors.ground)[0])
}
