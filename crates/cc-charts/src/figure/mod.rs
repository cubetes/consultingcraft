//! Diagrams that SmartArt does not have. A figure is a list and a few choices, and `plan` turns it into shapes.
//!
//! PowerPoint gets one group for a figure. The list lies in the tag of that group, and the texts on the slide are the
//! newer ones: they are read back before every change.

mod board;
mod cards;
mod cogs;
mod common;
mod draw;
mod edit;
mod hub;
#[rustfmt::skip]
mod icon_set;
mod icons;
mod jigsaw;
mod layers;
mod make;
mod meters;
mod overlaps;
mod route;
mod small;
mod streams;
mod svg;
#[cfg(test)]
mod tests;
mod wheel;

pub(crate) use draw::{arc, polar};
pub use draw::{frame_of, height_of, holds, lines_of, steps_of};
pub use edit::Edit;
pub use icons::IconPicture;
pub use make::{Hand, Make};
pub use small::{Place, SmallShape};
pub use svg::svg;

use crate::pattern::Stop;
use crate::style::Style;
use draw::words_apart;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// x and y, y pointing down. All numbers are points on the slide.
pub type Point = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Wheel,
    Loop,
    Route,
    Hub,
    Cluster,
    Cards,
    Ribbons,
    Board,
    Layers,
    Jigsaw,
    Cogs,
    Meters,
    Streams,
    Overlaps,
}

/// What the user has written and chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub family: Family,
    pub rows: Vec<Row>,
    /// By the id of the choice, and only those that are not as usual.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub choices: BTreeMap<String, i32>,
    /// Texts that belong to no row, such as the one in the middle.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub words: BTreeMap<String, String>,
}

/// One line of the list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// 0 for a part, 1 for the heading of a group, 2 for the heading of several groups. What follows a heading with a
    /// lower level belongs to it.
    #[serde(default, skip_serializing_if = "is_part")]
    pub level: u8,
    /// The id of a picture from the set, shown in the part while the figure shows icons. Never for a heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// One for each column of the family. A line break starts the next phrase, which is a paragraph on the slide.
    pub cells: Vec<String>,
    /// Which row it was before a change, while the change runs.
    #[doc(hidden)]
    #[serde(skip)]
    pub was: Option<usize>,
}

fn is_part(level: &u8) -> bool {
    *level == 0
}

/// Something to choose in the panel, with what is chosen now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub id: &'static str,
    pub label: Cow<'static, str>,
    #[serde(flatten)]
    pub control: Control,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "control", rename_all = "snake_case")]
pub enum Control {
    /// Side by side, all in sight. `value` counts from 0.
    Pick { options: Vec<String>, value: i32 },
    /// Behind a menu button, for more than five or for long names.
    Menu { options: Vec<String>, value: i32 },
    Slide {
        least: i32,
        most: i32,
        step: i32,
        unit: &'static str,
        value: i32,
    },
    /// A field for one of the `words`.
    Words { value: String },
    /// Swatches to pick a color from.
    Colors { options: Vec<Tint>, value: i32 },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tint {
    pub name: String,
    /// None: the figure takes what reads best.
    pub rgb: Option<u32>,
}

/// Where a text on the slide comes from, so that what is typed there finds its way back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Cell(usize, usize),
    Words(String),
}

/// What a shape says about its part, apart from its color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Usual,
    /// The one part, layer or group that is highlighted.
    Marked,
    /// Beside a highlighted one.
    Back,
    /// Not filled: an open step of a meter, a hole.
    Empty,
}

/// What a shape is in the figure. A style has a rule for each of these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// A part itself: segment, circle, cog, piece, band without a result, full step of a meter.
    #[default]
    Part,
    /// The heading of a card, a ribbon or a row of a board.
    Heading,
    /// The quiet ground under a text: card text, board text, `Objective`, `Base`.
    Body,
    /// The measures of a board.
    Measure,
    /// The segment of a group in a ring.
    Ring,
    /// The ground of a layer.
    Layer,
    /// A box that stands on a layer.
    Tile,
    /// The middle of a wheel, loop or hub, the arrow of a stream's result.
    Core,
    /// A band that runs into a result, the ways in and out of a loop.
    Flow,
    /// A circle of the overlaps, or a field where circles meet.
    Area,
    /// The back of a ribbon.
    Fold,
    /// The path of a route and its ways.
    Road,
    /// A thin line that leads from a part to its text.
    Line,
    /// Small and full: dots, markers, arrow heads, chips, squares of a key.
    Mark,
    /// A picture from the icon set.
    Icon,
    /// A text without a shape.
    Words,
}

/// One shape on the slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// As PowerPoint's list of objects shows it. No two in a figure are the same.
    pub name: String,
    /// The row it belongs to. The first filled spot of a row shows its color in the panel.
    pub row: Option<usize>,
    pub role: Role,
    /// The full color that its fill stands for, or its line where it has no fill. A tint gives the color it is a tint of.
    pub own: u32,
    pub state: State,
    pub outline: Outline,
    /// With a gradient the color behind its words, for where a gradient cannot be drawn.
    pub fill: Option<u32>,
    pub line: Option<Line>,
    /// Clockwise, in degrees, around the middle of its frame.
    pub turn: f64,
    /// The space to the parts beside it, where several make up one body. `None`: it stands alone.
    pub joint: Option<f64>,
    /// How a style fills it.
    pub gradient: Option<Gradient>,
    pub text: Option<Text>,
}

/// Linear, over the box of the shape. One stop: the same all over, but see-through.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Clockwise from left to right.
    pub angle: f64,
    pub stops: Vec<Stop>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    /// `radius` 0 is a plain rectangle.
    Rounded {
        frame: Frame,
        radius: f64,
    },
    Oval(Frame),
    /// Two handles and the end of every step. All three are the same for the start and for a straight step.
    Path {
        steps: Vec<[Point; 3]>,
        is_closed: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub rgb: u32,
    pub weight_pt: f64,
    pub is_dashed: bool,
    /// At the start and at the end of an open path.
    pub ends: [End; 2],
    /// From 0 to 1, as `Stop::transparency`.
    pub clear: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum End {
    #[default]
    Plain,
    Arrow,
    Dot,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub paragraphs: Vec<Paragraph>,
    /// Where it stands. The lines break at its sides. Inside the frame of the outline.
    pub room: Frame,
    pub side: Side,
    pub stand: Stand,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub text: String,
    pub size_pt: f64,
    pub rgb: u32,
    /// In the strong font of the theme.
    pub is_strong: bool,
    /// Nothing for what the figure writes itself, such as a number.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stand {
    Top,
    Middle,
    Bottom,
}

/// The colors a figure is drawn in.
#[derive(Clone, Copy)]
pub struct Colors<'a> {
    pub style: &'a Style,
    /// The slide behind it, which can have another color than the theme.
    pub ground: u32,
}

/// Where a family differs when its list changes. Each says `None` when it is as usual.
struct Hooks {
    /// A choice whose value lies in the list.
    choose: fn(&mut Figure, &str, i32) -> Option<Result<(), String>>,
    add_group: fn(&mut Figure, Option<usize>) -> Option<Result<usize, String>>,
    /// The rows of a pasted table or list.
    paste: fn(&Figure, &[Vec<String>]) -> Option<Vec<Row>>,
    /// After every change of the rows: `was` says for each row which one it was before. Gives where the row `at` went.
    settle: fn(&mut Figure, was: &[Option<usize>], at: usize) -> usize,
}

const USUAL: Hooks = Hooks {
    choose: |_, _, _| None,
    add_group: |_, _| None,
    paste: |_, _| None,
    settle: |_, _, at| at,
};

/// What is special about a family. Everything else is the same for all of them.
struct Kind {
    /// In the menu and on the panel.
    name: &'static str,
    columns: &'static [&'static str],
    /// Which of them holds the name.
    name_column: usize,
    /// What the user calls one of its parts.
    part: &'static str,
    /// The highest level of a row.
    levels: u8,
    /// How many parts it can have.
    parts: (usize, usize),
    /// The ids of its text fields.
    words: &'static [&'static str],
    start: fn() -> Figure,
    choices: fn(&Figure, Colors) -> Vec<Choice>,
    plan: fn(&Figure, Frame, Colors) -> Vec<Spot>,
    hooks: Hooks,
}

impl Family {
    pub const ALL: [Family; 14] = [
        Family::Wheel,
        Family::Loop,
        Family::Route,
        Family::Hub,
        Family::Cluster,
        Family::Cards,
        Family::Ribbons,
        Family::Board,
        Family::Layers,
        Family::Jigsaw,
        Family::Cogs,
        Family::Meters,
        Family::Streams,
        Family::Overlaps,
    ];

    fn kind(self) -> &'static Kind {
        match self {
            Family::Wheel => &wheel::WHEEL,
            Family::Loop => &wheel::LOOP,
            Family::Route => &route::ROUTE,
            Family::Hub => &hub::HUB,
            Family::Cluster => &hub::CLUSTER,
            Family::Cards => &cards::CARDS,
            Family::Ribbons => &cards::RIBBONS,
            Family::Board => &board::BOARD,
            Family::Layers => &layers::LAYERS,
            Family::Jigsaw => &jigsaw::JIGSAW,
            Family::Cogs => &cogs::COGS,
            Family::Meters => &meters::METERS,
            Family::Streams => &streams::STREAMS,
            Family::Overlaps => &overlaps::OVERLAPS,
        }
    }

    pub fn name(self) -> &'static str {
        self.kind().name
    }

    pub fn columns(self) -> &'static [&'static str] {
        self.kind().columns
    }

    /// The column that holds the name of a part or a heading.
    pub fn name_column(self) -> usize {
        self.kind().name_column
    }

    /// The fewest and the most parts.
    pub fn parts(self) -> (usize, usize) {
        self.kind().parts
    }

    pub fn levels(self) -> u8 {
        self.kind().levels
    }

    /// As it comes from the menu.
    pub fn start(self) -> Figure {
        (self.kind().start)()
    }
}

impl Figure {
    /// What the panel offers for it now, from top to bottom.
    pub fn choices(&self, colors: Colors) -> Vec<Choice> {
        (self.family.kind().choices)(self, colors)
    }

    /// Whether its parts can carry icons.
    pub fn has_icons(&self) -> bool {
        self.chosen("icons").is_some()
    }

    /// All there are to choose from, also while the parts show none: picking one turns them on.
    pub fn icons(&self) -> Option<Vec<IconPicture>> {
        self.has_icons().then(IconPicture::all)
    }

    /// All shapes, those at the back first.
    pub fn plan(&self, area: Frame, colors: Colors) -> Vec<Spot> {
        (self.family.kind().plan)(self, area, colors)
    }

    /// As `plan`, in a style. `None` is Plain.
    pub fn drawn(&self, area: Frame, colors: Colors, make: Option<&Make>) -> Vec<Spot> {
        let plan = self.plan(area, colors);
        match make {
            Some(make) => words_apart(make.dress(plan, colors, self.family == Family::Meters).0),
            None => plan,
        }
    }

    /// As `drawn`, in the hand of a theme. It can add shapes: each stands right above the one that carries it.
    pub fn by_hand(&self, area: Frame, colors: Colors, hand: &Hand) -> Vec<Spot> {
        words_apart(hand.dress(self.plan(area, colors), colors, self.family).0)
    }

    /// The shape that stands for each row, among the shapes as they are drawn: the panel shows its color.
    pub fn row_shapes<'a>(&self, spots: &'a [Spot]) -> Vec<Option<&'a Spot>> {
        (0..self.rows.len())
            .map(|i| {
                spots
                    .iter()
                    // The hole a pulled piece leaves is pale; the piece itself gives the color.
                    .filter(|s| s.row == Some(i) && s.name != "Hole")
                    .find(|s| s.fill.is_some())
            })
            .collect()
    }

    /// What was chosen, or what is usual.
    fn choice(&self, id: &str, usual: i32) -> i32 {
        self.choices.get(id).copied().unwrap_or(usual)
    }

    fn words(&self, id: &str) -> &str {
        self.words.get(id).map_or("", String::as_str)
    }

    fn cell(&self, row: usize, column: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|r| r.cells.get(column))
            .map_or("", |text| text.trim())
    }

    /// The rows that are parts, by their place in the list.
    fn parts(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].level == 0)
            .collect()
    }
}
