//! The ready-made slides. Each is a small file in `slides/`: a name, a title and its pieces, with their places on a slide
//! of 960 x 540 pt.

use crate::figure::{arc, polar, End, Figure, Frame, Line, Outline, Paragraph, Side, Spot, Stand, Text};
use crate::sequence::{starter_datasheet, CompiledShape, CompiledShapeKind, SequenceChartKind, SequenceChartModel};
use cc_datasheet::Datasheet;
use cc_ooxml::persistence::RectPtBaseline;
use serde::Deserialize;
use std::sync::LazyLock;

/// The layouts behind the buttons of the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideLayout {
    Table,
    Chart,
    ChartTakeaway,
    TwoColumns,
    ThreeColumns,
    TwoCharts,
    FourCharts,
    FromTo,
    Summary,
}

impl SlideLayout {
    pub const ALL: [SlideLayout; 9] = [Self::Table, Self::Chart, Self::ChartTakeaway, Self::TwoColumns, Self::ThreeColumns, Self::TwoCharts, Self::FourCharts, Self::FromTo, Self::Summary];

    /// The id of its file.
    pub fn id(self) -> &'static str {
        match self {
            Self::Table => "text-table-with-tiles",
            Self::Chart => "stacked-columns",
            Self::ChartTakeaway => "chart-with-takeaway",
            Self::TwoColumns => "two-columns",
            Self::ThreeColumns => "three-columns",
            Self::TwoCharts => "two-charts",
            Self::FourCharts => "four-charts",
            Self::FromTo => "from-to",
            Self::Summary => "executive-summary",
        }
    }
}

/// What stands between the title and the source, with the text of a new one.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "piece", rename_all = "snake_case")]
pub enum Piece {
    /// A header and rows. `columns` says how wide each is to the others, `texts` the cells row by row.
    Table { columns: Vec<f64>, texts: Vec<String> },
    /// `data` is its sheet, row by row. Without it, that of a new chart of this kind.
    Chart {
        chart: SequenceChartKind,
        heading: String,
        #[serde(default)]
        data: Vec<Vec<String>>,
    },
    /// Without a text, that of the one in the ribbon.
    TakeawayColumn {
        #[serde(default)]
        text: Option<String>,
    },
    TakeawayBox { text: String },
    Heading { text: String },
    /// A text column: a heading, and text below.
    Card { text: String },
    /// A wide tile: a statement, and a line of detail.
    Row { text: String },
    /// A large number, and what it counts below.
    KeyFigure { text: String },
    Arrow,
    Diagram(Figure),
}

/// The sheet of a new chart on a slide.
pub fn datasheet(name: &str, kind: SequenceChartKind, rows: &[Vec<String>]) -> Datasheet {
    if rows.is_empty() {
        return starter_datasheet(name, kind);
    }
    let mut ds = Datasheet::new(name, rows.len(), rows.iter().map(Vec::len).max().unwrap_or(1));
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
            ds.set_cell(r, c, cell.as_str());
        }
    }
    ds
}

#[derive(Debug, Clone, Deserialize)]
struct Placed {
    /// Left, top, width and height.
    at: [f64; 4],
    #[serde(flatten)]
    piece: Piece,
}

/// One ready-made slide.
#[derive(Debug, Clone, Deserialize)]
pub struct Slide {
    /// The name of its file.
    pub id: String,
    pub name: String,
    pub group: String,
    /// Words to find it by, besides its name.
    pub words: String,
    pub title: String,
    pieces: Vec<Placed>,
}

impl Slide {
    /// Its pieces, with their places on a slide of this size.
    pub fn slots(&self, size: (f64, f64)) -> Vec<(&Piece, RectPtBaseline)> {
        let (x, y) = (size.0 / 960.0, size.1 / 540.0);
        let scaled = |[left, top, width, height]: [f64; 4]| RectPtBaseline { left: left * x, top: top * y, width: width * x, height: height * y };
        self.pieces.iter().map(|p| (&p.piece, scaled(p.at))).collect()
    }

    /// A copy with a title and a takeaway of one's own. An empty one leaves that part as it is.
    pub fn with_words(&self, title: &str, takeaway: &str) -> Slide {
        let mut slide = self.clone();
        let (title, takeaway) = (title.trim(), takeaway.trim());
        if !title.is_empty() {
            slide.title = title.into();
        }
        if takeaway.is_empty() {
            return slide;
        }
        let wide = slide.pieces.iter_mut().find_map(|p| match &mut p.piece {
            Piece::TakeawayBox { text } if p.at[2] >= 800.0 => Some(text),
            _ => None,
        });
        if let Some(text) = wide {
            *text = takeaway.into();
            return slide;
        }
        // What lay in 140..486 moves up into 140..428, so that the box fits below.
        const UP: f64 = 288.0 / 346.0;
        for Placed { at: [_, top, _, height], .. } in &mut slide.pieces {
            *top = 140.0 + (*top - 140.0) * UP;
            *height *= UP;
        }
        slide.pieces.push(Placed { at: [44.0, 440.0, 872.0, 46.0], piece: Piece::TakeawayBox { text: takeaway.into() } });
        slide
    }
}

/// What a ready-made slide sets on its chart. A total of 100 % says nothing, and it reaches into the heading. The
/// stacked bars here go both ways from zero, so their totals say nothing either.
pub fn settle(model: &mut SequenceChartModel) {
    if matches!(model.kind, SequenceChartKind::Stacked100Column | SequenceChartKind::Stacked100Bar | SequenceChartKind::StackedBar) {
        model.show_totals = false;
    }
}

/// The shapes of a compiled chart as the shapes of a picture. `ink` is for text without a color of its own.
pub fn chart_spots<'a>(shapes: impl IntoIterator<Item = &'a CompiledShape>, ink: u32) -> Vec<Spot> {
    shapes.into_iter().map(|s| chart_spot(s, ink)).collect()
}

fn chart_spot(shape: &CompiledShape, ink: u32) -> Spot {
    let b = shape.bounds_pt;
    let frame = Frame { x: b.left, y: b.top, width: b.width, height: b.height };
    let straight = |p: (f64, f64)| [p; 3];
    let path = |points: &[(f64, f64)], is_closed| Outline::Path { steps: points.iter().copied().map(straight).collect(), is_closed };
    let outline = match (shape.kind, shape.arc) {
        (CompiledShapeKind::Oval, _) => Outline::Oval(frame),
        (CompiledShapeKind::Pill, _) => Outline::Rounded { frame, radius: b.height / 2.0 },
        (CompiledShapeKind::Line | CompiledShapeKind::LeaderLine, _) => {
            let (x1, y1, x2, y2) = shape.line_endpoints.unwrap_or((b.left, b.top, b.left + b.width, b.top + b.height));
            path(&[(x1, y1), (x2, y2)], false)
        }
        (CompiledShapeKind::Polygon, _) => path(&shape.points, true),
        (CompiledShapeKind::Curve, _) => path(&shape.points, false),
        (CompiledShapeKind::Wedge, Some(a)) => {
            // A chart counts from three o'clock, `polar` from twelve.
            let (from, to) = (a.start_deg + 90.0, a.end_deg + 90.0);
            let to = if to < from { to + 360.0 } else { to };
            let (middle, radius) = ((b.left + b.width / 2.0, b.top + b.height / 2.0), b.width / 2.0);
            let mut steps = vec![straight(polar(middle, radius, from))];
            steps.extend(arc(middle, radius, from, to));
            if a.hole > 0.0 {
                steps.push(straight(polar(middle, radius * a.hole, to)));
                steps.extend(arc(middle, radius * a.hole, to, from));
            } else {
                steps.push(straight(middle));
            }
            Outline::Path { steps, is_closed: true }
        }
        _ => Outline::Rounded { frame, radius: 0.0 },
    };
    let line = shape.line_rgb.map(|rgb| Line {
        rgb,
        weight_pt: shape.line_weight_pt.max(0.5),
        is_dashed: shape.dash_style.is_some_and(|d| d > 1),
        ends: [End::Plain, if shape.arrow { End::Arrow } else { End::Plain }],
        clear: 0.0,
    });
    let text = shape.text.as_deref().filter(|t| !t.is_empty()).map(|t| {
        let size_pt = if shape.font_size_pt > 0.0 { shape.font_size_pt } else { 10.0 };
        // PowerPoint does not wrap a label. Our widths are estimates, so give it room on the side it grows to.
        let slack = if shape.kind == CompiledShapeKind::TextLabel { 80.0 } else { 0.0 };
        let (side, x) = match shape.align {
            2 => (Side::Middle, frame.x - slack / 2.0),
            3 => (Side::Right, frame.x - slack),
            _ => (Side::Left, frame.x),
        };
        let paragraph = |line: &str| Paragraph { text: line.into(), size_pt, rgb: shape.text_rgb.unwrap_or(ink), is_strong: shape.bold, source: None };
        Text { paragraphs: t.split(['\r', '\n']).map(paragraph).collect(), room: Frame { x, width: frame.width + slack, ..frame }, side, stand: Stand::Middle }
    });
    Spot {
        name: shape.cc_shape_id.clone(),
        row: None,
        role: Default::default(),
        own: shape.fill_rgb.or(shape.line_rgb).unwrap_or(ink),
        state: Default::default(),
        outline,
        fill: shape.fill_rgb,
        line,
        turn: 0.0,
        joint: None,
        gradient: None,
        text,
    }
}

/// In the order of the Library: by group.
const FILES: [&str; 70] = [
    include_str!("../slides/contact.json"),
    include_str!("../slides/agenda-with-times.json"),
    include_str!("../slides/section.json"),
    include_str!("../slides/appendix.json"),
    include_str!("../slides/disclaimer.json"),
    include_str!("../slides/executive-summary.json"),
    include_str!("../slides/summary-with-numbers.json"),
    include_str!("../slides/situation-problem-answer.json"),
    include_str!("../slides/key-questions.json"),
    include_str!("../slides/assumptions.json"),
    include_str!("../slides/two-columns.json"),
    include_str!("../slides/three-columns.json"),
    include_str!("../slides/four-columns.json"),
    include_str!("../slides/columns-with-numbers.json"),
    include_str!("../slides/text-table-with-tiles.json"),
    include_str!("../slides/points-with-takeaway.json"),
    include_str!("../slides/three-quotes.json"),
    include_str!("../slides/case-example.json"),
    include_str!("../slides/chart-with-takeaway.json"),
    include_str!("../slides/stacked-columns.json"),
    include_str!("../slides/shares-over-time.json"),
    include_str!("../slides/grouped-columns.json"),
    include_str!("../slides/ranked-bars.json"),
    include_str!("../slides/lines-with-takeaway.json"),
    include_str!("../slides/areas.json"),
    include_str!("../slides/scatter.json"),
    include_str!("../slides/waterfall-with-takeaway.json"),
    include_str!("../slides/marimekko.json"),
    include_str!("../slides/pie-with-points.json"),
    include_str!("../slides/two-charts.json"),
    include_str!("../slides/four-charts.json"),
    include_str!("../slides/chart-with-table.json"),
    include_str!("../slides/three-key-figures.json"),
    include_str!("../slides/six-key-figures.json"),
    include_str!("../slides/table-with-numbers.json"),
    include_str!("../slides/from-to.json"),
    include_str!("../slides/options-side-by-side.json"),
    include_str!("../slides/two-by-two.json"),
    include_str!("../slides/competitors.json"),
    include_str!("../slides/benchmark.json"),
    include_str!("../slides/four-fields.json"),
    include_str!("../slides/feature-check.json"),
    include_str!("../slides/pros-and-cons.json"),
    include_str!("../slides/business-case.json"),
    include_str!("../slides/recommendation.json"),
    include_str!("../slides/decision-paper.json"),
    include_str!("../slides/options-with-rating.json"),
    include_str!("../slides/risk-map.json"),
    include_str!("../slides/what-moves-the-result.json"),
    include_str!("../slides/plan-with-milestones.json"),
    include_str!("../slides/phases.json"),
    include_str!("../slides/next-steps.json"),
    include_str!("../slides/roadmap.json"),
    include_str!("../slides/timeline.json"),
    include_str!("../slides/status-report.json"),
    include_str!("../slides/three-steps.json"),
    include_str!("../slides/steps-with-details.json"),
    include_str!("../slides/funnel.json"),
    include_str!("../slides/customer-journey.json"),
    include_str!("../slides/team.json"),
    include_str!("../slides/responsibilities.json"),
    include_str!("../slides/organization.json"),
    include_str!("../slides/stakeholders.json"),
    include_str!("../slides/profile.json"),
    include_str!("../slides/pyramid.json"),
    include_str!("../slides/loop.json"),
    include_str!("../slides/hub.json"),
    include_str!("../slides/three-circles.json"),
    include_str!("../slides/layers.json"),
    include_str!("../slides/honeycomb.json"),
];

/// A file that cannot be read is left out; a test sees to it that there is none.
pub static SLIDES: LazyLock<Vec<Slide>> = LazyLock::new(|| FILES.iter().filter_map(|file| serde_json::from_str(file).ok()).collect());

/// The charts on all of them, with their kind and their made-up numbers.
pub fn charts() -> impl Iterator<Item = (SequenceChartKind, &'static [Vec<String>])> {
    SLIDES.iter().flat_map(|slide| &slide.pieces).filter_map(|p| if let Piece::Chart { chart, data, .. } = &p.piece { Some((*chart, data.as_slice())) } else { None })
}

pub fn slide(id: &str) -> Option<&'static Slide> {
    SLIDES.iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet};
    use crate::style::Look;
    use std::fmt::Write as _;

    /// 16:9 and 4:3.
    const SIZES: [(f64, f64); 3] = [(960.0, 540.0), (720.0, 405.0), (720.0, 540.0)];

    /// The nine layouts as they were when they were code. Nothing on a slide they add may change.
    const TODAY: &str = r"
Table|table|Topic~What we see~What we do~First topic~What is true today, with a number~The step to take~Second topic~What is true today, with a number~The step to take~Third topic~What is true today, with a number~The step to take|44.0000,140.0000,872.0000,346.0000
Chart|chart|What is shown, $M|44.0000,140.0000,872.0000,346.0000
ChartTakeaway|chart|What is shown, $M|44.0000,140.0000,573.3333,346.0000
ChartTakeaway|takeaway||641.3333,140.0000,274.6667,346.0000
TwoColumns|card|First option\rSay what the reader needs to know about it, in two or three short sentences.|44.0000,140.0000,424.0000,346.0000
TwoColumns|card|Second option\rSay how it differs from the first one, and what speaks for it.|492.0000,140.0000,424.0000,346.0000
ThreeColumns|card|First point\rSay what the reader needs to know about it, in two or three short sentences.|44.0000,140.0000,274.6667,346.0000
ThreeColumns|card|Second point\rKeep the same order in every column, so that they are easy to compare.|342.6667,140.0000,274.6667,346.0000
ThreeColumns|card|Third point\rEnd with what follows from it.|641.3333,140.0000,274.6667,346.0000
TwoCharts|chart|What the first chart shows, $M|44.0000,140.0000,424.0000,346.0000
TwoCharts|chart|What the second chart shows, $M|492.0000,140.0000,424.0000,346.0000
FourCharts|chart|First measure, $M|44.0000,140.0000,424.0000,168.0000
FourCharts|chart|Second measure, $M|492.0000,140.0000,424.0000,168.0000
FourCharts|chart|Third measure, $M|44.0000,318.0000,424.0000,168.0000
FourCharts|chart|Fourth measure, $M|492.0000,318.0000,424.0000,168.0000
FromTo|heading|From: how it works today|44.0000,140.0000,424.0000,28.0000
FromTo|heading|To: how it should work|492.0000,140.0000,424.0000,28.0000
FromTo|row|First topic\rHow it is done today|44.0000,178.0000,424.0000,96.0000
FromTo|arrow||472.0000,218.0000,16.0000,16.0000
FromTo|row|First change\rHow it will be done|492.0000,178.0000,424.0000,96.0000
FromTo|row|Second topic\rWhat gets in the way today|44.0000,284.0000,424.0000,96.0000
FromTo|arrow||472.0000,324.0000,16.0000,16.0000
FromTo|row|Second change\rWhat takes that away|492.0000,284.0000,424.0000,96.0000
FromTo|row|Third topic\rWhat it costs today|44.0000,390.0000,424.0000,96.0000
FromTo|arrow||472.0000,430.0000,16.0000,16.0000
FromTo|row|Third change\rWhat it will bring|492.0000,390.0000,424.0000,96.0000
Summary|row|The first conclusion, in one bold sentence\rOne line with the fact or number that proves it|44.0000,140.0000,872.0000,108.6667
Summary|row|The second conclusion, in one bold sentence\rOne line with the fact or number that proves it|44.0000,258.6667,872.0000,108.6667
Summary|row|What should be decided now, in one bold sentence\rOne line on who does what, and by when|44.0000,377.3333,872.0000,108.6667
";

    fn apart(a: &RectPtBaseline, b: &RectPtBaseline) -> bool {
        let e = 0.01;
        a.left + a.width <= b.left + e || b.left + b.width <= a.left + e || a.top + a.height <= b.top + e || b.top + b.height <= a.top + e
    }

    #[test]
    fn every_file_can_be_read_and_is_listed_once() {
        for file in FILES {
            serde_json::from_str::<Slide>(file).unwrap_or_else(|e| panic!("{e}: {file}"));
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("slides");
        let mut there: Vec<String> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
        let mut listed: Vec<String> = SLIDES.iter().map(|s| s.id.clone()).collect();
        there.sort();
        listed.sort();
        assert_eq!(listed, there, "each file is in FILES, and its id is its name");
        for layout in SlideLayout::ALL {
            assert!(slide(layout.id()).is_some(), "{layout:?}");
        }
    }

    #[test]
    fn no_piece_lies_outside_its_slide_or_on_another_one() {
        // Each also with a takeaway of one's own.
        let all: Vec<Slide> = SLIDES.iter().flat_map(|f| [f.clone(), f.with_words("", "What follows from it.")]).collect();
        for (file, (w, h)) in all.iter().flat_map(|f| SIZES.map(|s| (f, s))) {
            let (x, y) = (w / 960.0, h / 540.0);
            let pieces = file.slots((w, h));
            let id = &file.id;
            assert!(!pieces.is_empty() && !file.name.is_empty() && !file.group.is_empty() && !file.words.is_empty() && !file.title.is_empty(), "{id}");
            for (i, (piece, r)) in pieces.iter().enumerate() {
                if let Piece::Table { columns, texts } = piece {
                    assert!(!columns.is_empty() && texts.len() % columns.len() == 0 && texts.len() >= 2 * columns.len(), "{id}: a header and rows");
                }
                assert!(r.left >= 44.0 * x - 0.01 && r.left + r.width <= 916.0 * x + 0.01, "{id} {w}x{h} {piece:?}: {r:?}");
                assert!(r.top >= 140.0 * y - 0.01 && r.top + r.height <= 486.0 * y + 0.01, "{id} {w}x{h} {piece:?}: {r:?}");
                for (other, q) in &pieces[i + 1..] {
                    assert!(apart(r, q), "{id} {w}x{h}: {piece:?} on {other:?}");
                }
            }
        }
    }

    #[test]
    fn a_takeaway_of_ones_own_goes_into_the_wide_box_or_under_the_pieces() {
        let boxes = |s: &Slide| s.pieces.iter().filter_map(|p| match &p.piece {
            Piece::TakeawayBox { text } => Some((p.at, text.clone())),
            _ => None,
        }).collect::<Vec<_>>();
        let (mut replaced, mut added) = (0, 0);
        for file in SLIDES.iter() {
            let same = file.with_words("  ", " ");
            assert!(same.title == file.title && same.slots((960.0, 540.0)) == file.slots((960.0, 540.0)), "{}", file.id);
            let own = file.with_words(" Ours ", " So this. ");
            assert_eq!(own.title, "Ours");
            let wide = boxes(file).into_iter().filter(|(at, _)| at[2] >= 800.0).count();
            if wide == 1 {
                replaced += 1;
                assert_eq!(own.pieces.len(), file.pieces.len(), "{}", file.id);
                assert!(boxes(&own).iter().any(|(at, text)| at[2] >= 800.0 && text == "So this."), "{}", file.id);
            } else {
                added += 1;
                assert_eq!(own.pieces.len(), file.pieces.len() + 1, "{}", file.id);
                assert_eq!(boxes(&own).last(), Some(&([44.0, 440.0, 872.0, 46.0], "So this.".to_string())), "{}", file.id);
                for (old, new) in file.pieces.iter().zip(&own.pieces) {
                    let k = 288.0 / 346.0;
                    assert_eq!(new.at, [old.at[0], 140.0 + (old.at[1] - 140.0) * k, old.at[2], old.at[3] * k], "{}", file.id);
                }
            }
        }
        assert!(replaced > 0 && added > 0, "{replaced} {added}");
    }

    #[test]
    fn the_nine_layouts_are_as_they_were() {
        let mut now = String::from("\n");
        for layout in SlideLayout::ALL {
            let file = slide(layout.id()).unwrap();
            assert_eq!(file.title, "The title says the conclusion in one sentence", "{layout:?}");
            for (piece, r) in file.slots((960.0, 540.0)) {
                let (kind, texts): (&str, Vec<&String>) = match piece {
                    Piece::Table { columns, texts } if columns.as_slice() == [1.0; 3] => ("table", texts.iter().collect()),
                    Piece::Chart { chart: SequenceChartKind::StackedColumn, heading, data } if data.is_empty() => ("chart", vec![heading]),
                    Piece::TakeawayColumn { text: None } => ("takeaway", vec![]),
                    Piece::Heading { text } => ("heading", vec![text]),
                    Piece::Card { text } => ("card", vec![text]),
                    Piece::Row { text } => ("row", vec![text]),
                    Piece::Arrow => ("arrow", vec![]),
                    _ => ("not one of the nine", vec![]),
                };
                let texts = texts.into_iter().map(String::as_str).collect::<Vec<_>>().join("~").replace('\r', "\\r");
                writeln!(now, "{layout:?}|{kind}|{texts}|{:.4},{:.4},{:.4},{:.4}", r.left, r.top, r.width, r.height).unwrap();
            }
        }
        assert_eq!(now.lines().collect::<Vec<_>>(), TODAY.lines().collect::<Vec<_>>());
    }

    /// Everything a slide says in words, its diagrams and tables too.
    fn said(id: &str) -> String {
        let texts = slide(id).unwrap().pieces.iter().flat_map(|p| match &p.piece {
            Piece::Table { texts, .. } => texts.clone(),
            Piece::Diagram(figure) => figure.rows.iter().flat_map(|r| r.cells.clone()).collect(),
            Piece::TakeawayColumn { text } => text.clone().into_iter().collect(),
            Piece::TakeawayBox { text } | Piece::KeyFigure { text } | Piece::Heading { text } | Piece::Card { text } | Piece::Row { text } => vec![text.clone()],
            Piece::Chart { .. } | Piece::Arrow => Vec::new(),
        });
        texts.collect::<Vec<_>>().join("\r")
    }

    fn numbers_of(id: &str) -> &'static [Vec<String>] {
        let data = slide(id).unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::Chart { data, .. } => Some(data.as_slice()),
            _ => None,
        });
        data.unwrap()
    }

    #[test]
    fn the_numbers_of_a_slide_agree_with_each_other_and_with_its_title() {
        let says = |id: &str, text: &str| assert!(said(id).contains(text), "{id} should say {text:?}: {}", said(id));
        // The money: what goes out once, what comes in each year, and when the first is back.
        let cash: Vec<f64> = numbers_of("business-case")[1][1..5].iter().map(|v| v.parse().unwrap()).collect();
        let (mut left, mut months) = (-cash[0], 0.0);
        for year in &cash[1..] {
            months += 12.0 * (left / year).min(1.0);
            left -= year.min(left);
        }
        assert_eq!(slide("business-case").unwrap().title, format!("The money is back after {months:.0} months"));
        says("business-case", &format!("{months:.0}\rmonths"));
        says("business-case", &format!("${:.0}M", -cash[0]));
        says("business-case", &format!("+${:.0}M", cash.iter().sum::<f64>()));
        // The funnel: how many of each step go on to the next.
        let counts: Vec<f64> = slide("funnel").unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::Diagram(figure) => Some(figure.rows.iter().map(|r| r.cells[0].split(' ').next().unwrap().replace(',', "").parse().unwrap()).collect()),
            _ => None,
        }).unwrap();
        for pair in counts.windows(2) {
            says("funnel", &format!("\t{:.0}%", 100.0 * pair[1] / pair[0]));
        }
        assert_eq!((counts[0] / counts[counts.len() - 1]).round(), 13.0);
        assert!(slide("funnel").unwrap().title.starts_with("One in thirteen"));
        // The summary speaks of the numbers our stacked columns start with.
        let sheet = starter_datasheet("s", SequenceChartKind::StackedColumn);
        let data = extract_series_from_datasheet(&sheet);
        let total = |year: usize| data.series.iter().map(|s| s.values[year]).sum::<f64>();
        let (us, eu) = (&data.series[0].values, &data.series[1].values);
        let money = [total(0), total(3), us[3] - us[0], eu[0], eu[3]].map(|v| format!("${v:.0}M"));
        let shares = [format!("{:.1}×", total(3) / total(0)), format!("{:.0}%", 100.0 * (us[3] - us[0]) / (total(3) - total(0))), format!("{:.1}×", eu[3] / eu[0])];
        for text in money.iter().chain(&shares) {
            says("summary-with-numbers", text);
        }
        // What the takeaway repeats, a point beside it says.
        let takeaway = slide("points-with-takeaway").unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::TakeawayColumn { text } => text.clone(),
            _ => None,
        }).unwrap();
        for number in takeaway.split('\r').filter_map(|line| line.split_once('\t')).map(|(_, number)| number) {
            assert_eq!(said("points-with-takeaway").matches(number).count(), 2, "{number}");
        }
        // The advice is the quickest way in its table, and the cheapest.
        let ways: Vec<(f64, f64)> = slide("recommendation").unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::Table { texts, .. } => Some(texts[4..].chunks(4).map(|row| (row[1].parse().unwrap(), row[2].trim_matches(['$', 'M']).parse().unwrap())).collect()),
            _ => None,
        }).unwrap();
        assert!(ways[1..].iter().all(|other| ways[0].0 < other.0 && ways[0].1 < other.1), "{ways:?}");
        // The dots of each option add up to its total.
        let dots: Vec<String> = said("options-with-rating").split('\r').map(str::to_owned).collect();
        let start = dots.iter().position(|t| t == "Reach").unwrap();
        for option in 0..3 {
            let score: usize = dots[start..start + 12].chunks(4).map(|row| row[option + 1].matches('●').count()).sum();
            assert_eq!(dots[start + 13 + option], score.to_string(), "option {option}");
        }
        // Each risk the takeaway names stands in the chart with that damage.
        for line in said("risk-map").split('\r').filter(|l| l.contains('\t')) {
            let (name, damage) = line.split_once('\t').unwrap();
            assert!(numbers_of("risk-map").iter().any(|row| row[0] == name && format!("${}M", row[2]) == damage), "{line}");
        }
        // The gap to the largest rival, and who is cheaper.
        let firm = |name: &str| numbers_of("competitors").iter().find(|row| row[0] == name).unwrap().clone();
        let number = |row: &[String], at: usize| row[at].parse::<f64>().unwrap();
        let (us, first, second) = (firm("Us"), firm("Northfield"), firm("Bluepeak"));
        says("competitors", &format!("+{:.1}\r", number(&us, 2) - number(&first, 2)));
        assert!([&first, &second].iter().all(|r| number(&us, 1) < number(r, 1) && number(&us, 2) > number(r, 2)));
        // Each status word is the color its share gets.
        let status = slide("status-report").unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::Diagram(figure) => Some(figure),
            _ => None,
        }).unwrap();
        let limit = |id: &str| status.words[id].parse::<u32>().unwrap();
        for row in &status.rows {
            let done: u32 = row.cells[1].trim_end_matches('%').parse().unwrap();
            let word = if done >= limit("high") { "On track" } else if done < limit("low") { "Late" } else { "At risk" };
            assert!(row.cells[2].starts_with(word), "{row:?}");
        }
        assert_eq!(status.rows.iter().filter(|r| r.cells[2].starts_with("On track")).count(), 2);
        // The two to win over are those against it.
        let field = |name: &str| numbers_of("stakeholders").iter().filter(|r| r[3] == name).map(|r| r[1].parse::<i32>().unwrap()).collect::<Vec<_>>();
        assert!(field("To win over").len() == 2 && field("To win over").iter().all(|s| *s < 0) && field("With us").iter().all(|s| *s > 0));
        // Profit and margin follow from revenue and cost, and the box repeats how much each grew.
        let cells = |id: &str| slide(id).unwrap().pieces.iter().find_map(|p| match &p.piece {
            Piece::Table { texts, .. } => Some(texts.clone()),
            _ => None,
        }).unwrap();
        let money: Vec<Vec<f64>> = cells("table-with-numbers")[5..].chunks(5).map(|row| row[1..].iter().map(|v| v.trim_end_matches('%').parse().unwrap()).collect()).collect();
        for ((&revenue, &cost), (&profit, &margin)) in money[0].iter().zip(&money[1]).zip(money[2].iter().zip(&money[3])) {
            assert_eq!((revenue - cost, (100.0 * profit / revenue).round()), (profit, margin), "{revenue}");
        }
        says("table-with-numbers", &format!("profit is up {:.1} times, revenue {:.1} times", money[2][3] / money[2][0], money[0][3] / money[0][0]));
        // What grew, and by how much.
        let ends = |id: &str, row: usize| {
            let values: Vec<f64> = numbers_of(id)[row][1..].iter().map(|v| v.parse().unwrap()).collect();
            (values[0], values[values.len() - 1])
        };
        let (shops, online) = (ends("areas", 1), ends("areas", 2));
        says("areas", &format!("{:.1}×", online.1 / online.0));
        says("areas", &format!("Online\t+${:.0}M\rShops\t−${:.0}M\rTotal\t+${:.0}M", online.1 - online.0, shops.0 - shops.1, online.1 - online.0 + shops.1 - shops.0));
        // What a shop sells per visit, by how much it trains.
        let average = |trains: &str| {
            let sales: Vec<f64> = numbers_of("scatter").iter().filter(|r| r[3] == trains).map(|r| r[2].parse().unwrap()).collect();
            sales.iter().sum::<f64>() / sales.len() as f64
        };
        let (much, little) = (average("10+ days"), average("< 10 days"));
        says("scatter", &format!("+{:.0}%\r", 100.0 * (much / little - 1.0)));
        says("scatter", &format!("10+ days\t${much:.0}\r< 10 days\t${little:.0}"));
        // The widest gap to the best is the one the title names.
        let gaps: Vec<i32> = (1..5).map(|at| numbers_of("benchmark")[2][at].parse::<i32>().unwrap() - numbers_of("benchmark")[1][at].parse::<i32>().unwrap()).collect();
        assert_eq!(gaps.iter().max(), Some(&gaps[2]), "{gaps:?}");
        says("benchmark", &format!("{}\rpoints behind", gaps[2]));
        // The bars go from the largest down, and the column says the same.
        let swings: Vec<i32> = numbers_of("what-moves-the-result")[2][1..].iter().map(|v| v.parse::<i32>().unwrap().abs()).collect();
        assert!(swings.windows(2).all(|pair| pair[0] > pair[1]), "{swings:?}");
        for (name, swing) in numbers_of("what-moves-the-result")[0][2..5].iter().zip(&swings[1..]) {
            says("what-moves-the-result", &format!("{name}\t±${swing}M"));
        }
        let launch = numbers_of("roadmap").iter().find(|row| row[1] == "Diamond").unwrap();
        assert!(launch[2].starts_with("2027-10") && slide("roadmap").unwrap().title.ends_with("October"), "{launch:?}");
        let pilot = numbers_of("plan-with-milestones").iter().find(|row| row[0] == "Pilot").unwrap();
        assert!(pilot[3].starts_with("2027-06") && slide("plan-with-milestones").unwrap().title.ends_with("June"), "{pilot:?}");
    }

    #[test]
    fn a_chart_of_shares_or_of_both_ways_has_no_totals() {
        for (kind, shows) in [(SequenceChartKind::Stacked100Column, false), (SequenceChartKind::StackedBar, false), (SequenceChartKind::StackedColumn, true)] {
            let mut model = SequenceChartModel::new("c", kind, RectPtBaseline { left: 44.0, top: 140.0, width: 872.0, height: 346.0 });
            settle(&mut model);
            assert_eq!(model.show_totals, shows, "{kind:?}");
        }
    }

    #[test]
    fn a_chart_keeps_to_its_place_in_every_theme() {
        for (file, size) in SLIDES.iter().flat_map(|f| SIZES.map(|s| (f, s))) {
            for (look, (piece, at)) in Look::ALL.into_iter().flat_map(|l| file.slots(size).into_iter().map(move |p| (l, p))) {
                let Piece::Chart { chart, heading, data } = piece else { continue };
                let mut m = SequenceChartModel::new("c", *chart, at);
                m.start_in(look);
                m.title = heading.clone();
                settle(&mut m);
                let c = compile_sequence_chart(&m, &extract_series_from_datasheet(&datasheet("s", m.kind, data)), None);
                for s in c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes) {
                    let b = s.bounds_pt;
                    let is_inside = b.left >= at.left - 0.5 && b.left + b.width <= at.left + at.width + 0.5 && b.top >= at.top - 0.5 && b.top + b.height <= at.top + at.height + 0.5;
                    assert!(is_inside, "{} {size:?} {look:?} {}: {b:?} outside {at:?}", file.id, s.cc_shape_id);
                }
            }
        }
    }
}
