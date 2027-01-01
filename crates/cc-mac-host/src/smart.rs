//! Boxes that line up by themselves: process flows and smart text boxes. `cc_core::smartgrid` decides where they go.
//!
//! The tag on each box is all there is. A box deleted, copied or moved by PowerPoint needs no record brought up to date.

use crate::arrange::{object_ids, union, MSO_BRING_TO_FRONT};
use crate::com::{ole_color_to_rgb, ComDispatch, ComVariant};
use crate::elements::{clear_of, dispatch};
use crate::host::MacPowerPointHost;
use crate::parts::{on_ground, repaint, Paint, MARGIN, MSO_SHAPE_ROUNDED};
use crate::table::bands;
use crate::take_over::forget_looks as forget_all_looks;
use cc_charts::palette::{contrast_ratio, pick_contrast_text_rgb, readable_on};
use cc_charts::style::{Look, Style};
use cc_core::smartgrid::{
    adopt, homes, lay_out, open_place, place_symbols, resting, swap_places, symbol_room, tell_copies_apart, Cell, GridKind, Live, Names, FLOW_TIP, SYMBOL,
    TILE_OVERLAP, TILE_RADIUS,
};
use cc_office_com::{HostError, OfficeHost, RectPt, SelectionKind, SelectionSnapshot, ShapeSnapshot};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const TAG_CELL: &str = "CC_CELL";
const MSO_SHAPE_PENTAGON: i32 = 51;
const MSO_SHAPE_CHEVRON: i32 = 52;
const MSO_ANCHOR_TOP: i32 = 1;
const MSO_ANCHOR_MIDDLE: i32 = 3;
const MSO_ANCHOR_BOTTOM: i32 = 4;
const FONT_SIZE_PT: f64 = 14.0;

pub(crate) fn cell(shape: &ShapeSnapshot) -> Option<Cell> {
    cell_in(&shape.tags)
}

fn cell_in(tags: &[(String, String)]) -> Option<Cell> {
    tags.iter().find(|(key, _)| key == TAG_CELL).and_then(|(_, json)| Cell::read(json))
}

fn spans(b: &RectPt) -> [(f64, f64); 2] {
    [(b.left, b.width), (b.top, b.height)]
}

fn live_boxes(shapes: &[ShapeSnapshot]) -> Vec<Live> {
    shapes.iter().filter_map(|s| Some(Live { id: s.shape_id, cell: cell(s)?, now: spans(&s.bounds_pt) })).collect()
}

/// A copy PowerPoint made carries the tags of the original until the next edit. This tells everybody that it is a grid of
/// its own.
pub(crate) fn name_copies(slide: u32, shapes: &mut [ShapeSnapshot]) {
    let mut live = live_boxes(shapes);
    COPIES.with_borrow_mut(|copies| {
        // The ids start again on every slide.
        if copies.slide != slide {
            (copies.slide, copies.names) = (slide, Names::new());
        }
        tell_copies_apart(&mut live, &mut copies.names);
    });
    for copy in live.iter().filter(|b| is_new_copy(b.id)) {
        let tags = shapes.iter_mut().filter(|s| s.shape_id == copy.id).flat_map(|s| &mut s.tags);
        for (_, json) in tags.filter(|(key, _)| key == TAG_CELL) {
            *json = serde_json::to_string(&copy.cell).unwrap_or_default();
        }
    }
}

fn is_new_copy(id: u32) -> bool {
    COPIES.with_borrow(|copies| copies.names.keys().any(|(_, copy)| *copy == id))
}

/// The text of step `col`, when nobody has given it a name yet.
fn numbered(text: &str, col: usize) -> Option<String> {
    let number: usize = text.strip_prefix("Step ")?.parse().ok()?;
    (number != col + 1).then(|| format!("Step {}", col + 1))
}

/// Narrowest box in which no word of the text is broken.
// lean: letters count as 0.55 of the font size each, wide enough for usual text fonts; ask PowerPoint for the width of
// the words if a display font ever breaks one.
fn width_need(text: &str, font_size_pt: f64, cell: &Cell) -> f64 {
    let longest = text.split_whitespace().map(|word| word.chars().count()).max().unwrap_or(1);
    let shape = if cell.kind == GridKind::Flow { 2.0 * FLOW_TIP } else { 0.0 };
    longest as f64 * font_size_pt * 0.55 + 2.0 * cell.margins().0 + shape
}

pub(crate) fn is_header(cell: &Cell) -> bool {
    cell.kind == GridKind::Table && cell.place[1] == 0
}

fn frame_of(cell: &Cell) -> RectPt {
    let [(left, width), (top, height)] = cell.at;
    RectPt { left, top, width, height }
}

/// One step, one box, or a table with a header and three rows, where a slide has room for it.
fn new_cells(kind: GridKind, look: Look, slide: (f64, f64)) -> Vec<Cell> {
    const COLUMNS: usize = 3;
    let table_width = slide.0 - 2.0 * MARGIN;
    let ([width, height], [columns, rows]) = match kind {
        GridKind::Flow => ([160.0, 60.0], [1, 1]),
        GridKind::Table => ([(table_width + (COLUMNS - 1) as f64 * TILE_OVERLAP) / COLUMNS as f64, slide.1 * 96.0 / 540.0], [COLUMNS, 4]),
        GridKind::Boxes => ([200.0, 90.0], [1, 1]),
    };
    let start = match kind {
        GridKind::Table => [MARGIN, slide.1 * 140.0 / 540.0],
        _ => [(slide.0 - width) / 2.0, (slide.1 - height) / 2.0],
    };
    let cell = |place: [usize; 2]| {
        let want = [width, if kind == GridKind::Table && place[1] == 0 { 28.0 } else { height }];
        let at = [(start[0], want[0]), (start[1], want[1])];
        Cell { grid: String::new(), kind, place, slot: None, want, at, symbols: 0, look: Some(look.id().into()) }
    };
    let places = (0..rows).flat_map(|row| (0..columns).map(move |column| [column, row]));
    let mut boxes: Vec<Live> = places.map(cell).map(|cell| Live { id: 0, now: cell.at, cell }).collect();
    let needs = vec![0.0; boxes.len()];
    lay_out(&mut boxes, &needs, 0, slide.0);
    lay_out(&mut boxes, &needs, 1, slide.1);
    boxes.into_iter().map(|b| b.cell).collect()
}

/// The table of a new slide, as large as its place: a header, and rows that share what that and the gaps leave, in
/// columns as wide to each other as `columns` says.
pub(crate) fn room_for_table(look: Look, at: RectPt, slide: (f64, f64), columns: &[f64], rows: usize) -> Vec<Cell> {
    const HEADER: f64 = 28.0;
    let body = rows.saturating_sub(1).max(1) as f64;
    let height = (at.height - HEADER - body * 10.0) / body;
    // The cells of a row lie over each other's round corners.
    let room = at.width + (columns.len() - 1) as f64 * TILE_OVERLAP;
    let all: f64 = columns.iter().sum();
    let mut left = at.left;
    let spans: Vec<(f64, f64)> = columns.iter().map(|share| {
        let span = (left, room * share / all);
        left += span.1 - TILE_OVERLAP;
        span
    }).collect();
    let cells = (0..rows).flat_map(|row| spans.iter().enumerate().map(move |(column, &(left, width))| {
        let want = [width, if row == 0 { HEADER } else { height }];
        Cell { grid: String::new(), kind: GridKind::Table, place: [column, row], slot: None, want, at: [(left, want[0]), (at.top, want[1])], symbols: 0, look: Some(look.id().into()) }
    }));
    let mut boxes: Vec<Live> = cells.map(|cell| Live { id: 0, now: cell.at, cell }).collect();
    let needs = vec![0.0; boxes.len()];
    lay_out(&mut boxes, &needs, 1, slide.1);
    boxes.into_iter().map(|b| b.cell).collect()
}

/// How a box looks in a theme, on a slide of this color. `None` is the color of the theme.
pub(crate) fn box_paint(cell: &Cell, s: &Style, at: RectPt, slide_rgb: Option<u32>) -> Paint {
    let plain = |fill, text_rgb| Paint {
        at,
        fill: Some(fill),
        line: None,
        font: s.font.clone(),
        size_pt: FONT_SIZE_PT,
        text_rgb,
        is_bold: Some(false),
        is_underlined: Some(false),
        is_centered: Some(false),
    };
    let new = match cell.kind {
        GridKind::Flow => Paint { is_centered: Some(true), ..plain(s.series[0], pick_contrast_text_rgb(s.series[0])) },
        // Its fill is seen through.
        GridKind::Table if is_header(cell) => Paint { size_pt: 12.0, ..plain(s.card, readable_on(s.soft, slide_rgb.unwrap_or(s.ground))) },
        GridKind::Table if cell.place[0] == 0 => {
            // A light cut is made for large titles only.
            let font = if s.font_title.ends_with("Light") { &s.font } else { &s.font_title };
            Paint { font: font.clone(), size_pt: 24.0, ..plain(s.card, s.ink) }
        }
        _ => plain(s.card, s.ink),
    };
    on_ground(new, s, slide_rgb)
}

/// How a box looked when it was painted in this theme, as far as `live` still tells. The slide had the color of the theme
/// then, the one it has now, that of a blank deck, or that of the box.
fn paint_then(cell: &Cell, s: &Style, live: &Paint, slide_rgb: Option<u32>) -> Paint {
    let on = |rgb| box_paint(cell, s, live.at, rgb);
    let all = [Some(s.card), Some(0xFFFFFF), slide_rgb, None].map(on);
    // The last one of those that fit equally well.
    all.into_iter().max_by_key(|p| (p.fill == live.fill, p.text_rgb == live.text_rgb)).unwrap_or_else(|| on(None))
}

/// A color of the theme that stands out on this ground.
pub(crate) fn symbol_rgb(ground: u32, s: &Style) -> u32 {
    [s.series[0], s.accent, s.tile[3]].into_iter().find(|rgb| contrast_ratio(*rgb, ground) >= 3.0).unwrap_or_else(|| readable_on(s.accent, ground))
}

/// Also names a lock.
pub(crate) fn new_grid_name() -> String {
    static GRID_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("g{:x}_{:x}", ms, GRID_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// The boxes of the active slide.
pub(crate) struct Board {
    pub(crate) shapes: BTreeMap<u32, ComDispatch>,
    pub(crate) boxes: Vec<Live>,
    symbols: Vec<Live>,
    /// The box of each symbol.
    homes: Vec<Option<u32>>,
    /// Symbols that lie under their box, after PowerPoint brought it to the front.
    covered: Vec<u32>,
    slide: (f64, f64),
    /// Grids with more text than fits between the margins.
    squeezed: Vec<RectPt>,
}

impl Board {
    /// The boxes of the grid that this box is in, and all others.
    pub(crate) fn take_grid_of(&mut self, id: u32) -> (Vec<Live>, Vec<Live>) {
        let grid = self.boxes.iter().find(|b| b.id == id).map(|b| b.cell.grid.clone());
        self.boxes.drain(..).partition(|b| Some(&b.cell.grid) == grid.as_ref())
    }
}

/// The slide when nothing was left to do, and how the text of each box looked.
type Calm = (Vec<ShapeSnapshot>, BTreeMap<u32, TextLook>);

/// What the layout of a slide depends on.
type State = (u32, Vec<Live>, Vec<Option<String>>, BTreeMap<u32, TextLook>);

fn state(slide: u32, shapes: &[ShapeSnapshot], looks: &BTreeMap<u32, TextLook>) -> State {
    let texts = shapes.iter().filter(|s| cell(s).is_some()).map(|s| s.text.clone()).collect();
    (slide, live_boxes(shapes), texts, looks.clone())
}

/// PowerPoint tells nobody when it moves, deletes or fills a box, so each look at the slide has to find out.
#[derive(Default)]
struct Seen {
    slide: u32,
    last: Vec<ShapeSnapshot>,
    calm: Option<Calm>,
    /// What was taken care of already. It comes back when that is undone, or when it failed.
    known: Vec<State>,
    squeezed: Vec<RectPt>,
}

/// Which shapes are copies, see `tell_copies_apart`.
#[derive(Default)]
struct Copies {
    deck: String,
    slide: u32,
    names: Names,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
    static COPIES: RefCell<Copies> = RefCell::default();
}

/// The slide as it was is no longer one undo away.
pub(crate) fn forget_looks() {
    SEEN.with_borrow_mut(|seen| (seen.calm, seen.last) = (None, Vec::new()));
}

pub(crate) fn squeezed_grids() -> Vec<RectPt> {
    SEEN.with_borrow(|seen| seen.squeezed.clone())
}

impl Seen {
    /// Undoing would first meet what is typed outside of the grids, and nobody could tell that it was lost.
    fn note_typing(&mut self, snap: &SelectionSnapshot) {
        let is_in_box = snap.shapes.iter().any(|s| snap.selected_shape_ids.contains(&s.shape_id) && cell(s).is_some());
        self.calm = self.calm.take().filter(|_| is_in_box);
    }
}

impl MacPowerPointHost {
    /// After an edit of ours, so that the grids follow in the same undo step.
    pub(crate) fn tidy_boxes(&self) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        if !snap.shapes.iter().any(|s| cell(s).is_some() || is_new_copy(s.shape_id)) {
            return Ok(());
        }
        let mut board = self.board(&snap)?;
        self.adopt_all(&mut board);
        self.settle(&mut board, true)?;
        forget_looks();
        Ok(())
    }

    pub(crate) fn board(&self, snap: &SelectionSnapshot) -> Result<Board, HostError> {
        let shapes: BTreeMap<u32, ComDispatch> = self.slide_stack(&self.active_slide()?)?.into_iter().collect();
        let mut live = live_boxes(&snap.shapes);
        let away: Vec<Vec<Cell>> = shapes.iter().map(|(id, shape)| self.cells_out_of_sight(shape, snap.shapes.iter().all(|s| s.shape_id != *id))).collect();
        let resting = resting(&live, &away);
        live.retain(|b| !resting.contains(&b.cell.grid));
        let (boxes, symbols) = live.into_iter().partition(|b| b.cell.slot.is_none());
        let covers = |b: &ShapeSnapshot, s: &ShapeSnapshot| b.z_order > s.z_order && cell(b).zip(cell(s)).is_some_and(|(b, s)| b.holds(&s));
        let covered = snap.shapes.iter().filter(|s| snap.shapes.iter().any(|b| covers(b, s))).map(|s| s.shape_id).collect();
        Ok(Board {
            shapes,
            boxes,
            symbols,
            homes: Vec::new(),
            covered,
            slide: self.active_slide_transform()?.slide_size_pt,
            squeezed: Vec::new(),
        })
    }

    /// The cell of a hidden shape, and those in a group.
    fn cells_out_of_sight(&self, shape: &ComDispatch, is_hidden: bool) -> Vec<Cell> {
        let cell_of = |shape: &ComDispatch| cell_in(&self.read_tags_from_dispatch(shape));
        // Only a group has any.
        let items = shape.get_dispatch("GroupItems").ok();
        let count = items.as_ref().and_then(|items| items.get_i32("Count").ok()).unwrap_or(0);
        let item = |i: i32| items.as_ref()?.call_get_with_args("Item", &[ComVariant::from_i32(i, self.app.ops())]).ok()?.into_dispatch();
        is_hidden.then(|| cell_of(shape)).flatten().into_iter().chain((1..=count).filter_map(item).filter_map(|item| cell_of(&item))).collect()
    }

    /// Adds a step after the selected one, or starts a new flow. The same for text boxes.
    pub fn insert_box(&self, kind: GridKind) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let selected = snap.shapes.iter().find(|s| {
            snap.selected_shape_ids.contains(&s.shape_id) && cell(s).is_some_and(|c| c.kind == kind && c.slot.is_none())
        });
        if let Some(selected) = selected {
            return self.add_next(selected.shape_id, usize::from(kind == GridKind::Table));
        }
        self.add_grid(kind, None, &snap.shapes.iter().map(|s| s.bounds_pt).collect::<Vec<_>>(), &[])
    }

    /// A new grid clear of what is `taken`, or `at` the place of a new slide, with these texts row by row. A new slide
    /// also says how wide the columns of its table are to each other.
    pub(crate) fn add_grid(&self, kind: GridKind, at: Option<(RectPt, &[f64])>, taken: &[RectPt], texts: &[&str]) -> Result<(), HostError> {
        let look = self.deck_look();
        let slide = self.active_slide_transform()?.slide_size_pt;
        let mut cells = at.map_or_else(|| new_cells(kind, look, slide), |(at, columns)| room_for_table(look, at, slide, columns, texts.len() / columns.len().max(1)));
        let place = union(&cells.iter().map(frame_of).collect::<Vec<_>>());
        let spot = at.map_or_else(|| clear_of(place, taken), |(at, _)| at);
        let grid = new_grid_name();
        self.edit_step(|| {
            let slide_rgb = self.slide_rgb(&self.active_slide()?);
            let mut ids = Vec::new();
            for (i, cell) in cells.iter_mut().enumerate() {
                cell.grid = grid.clone();
                cell.at[0].0 += spot.left - place.left;
                cell.at[1].0 += spot.top - place.top;
                let shape = self.add_shape_at(if kind == GridKind::Flow { MSO_SHAPE_PENTAGON } else { MSO_SHAPE_ROUNDED }, frame_of(cell))?;
                if let Some(text) = texts.get(i) {
                    self.set_shape_text(&shape, text)?;
                }
                self.style_box(&shape, cell, look.style(), slide_rgb)?;
                self.write_cell(&shape, cell)?;
                self.fit_shape(&shape, cell)?;
                ids.push(shape.get_u32("Id")?);
            }
            // Not on a new slide, see `insert_layout`.
            if at.is_none() {
                self.select_shapes(&ids)?;
            }
            Ok(())
        })?;
        forget_all_looks();
        Ok(())
    }

    fn style_box(&self, shape: &ComDispatch, cell: &Cell, style: &Style, slide_rgb: Option<u32>) -> Result<(), HostError> {
        let ops = self.app.ops();
        if cell.kind == GridKind::Flow {
            self.set_shape_text(shape, "Step 1")?;
        }
        let frame = shape.get_dispatch("TextFrame")?;
        let (beside, above) = cell.margins();
        for (margin, size) in [("MarginLeft", beside), ("MarginRight", beside), ("MarginTop", above), ("MarginBottom", above)] {
            frame.put_prop(margin, ComVariant::from_f32(size as f32, ops))?;
        }
        frame.put_prop("WordWrap", ComVariant::from_i32(-1, ops))?;
        frame.put_prop("AutoSize", ComVariant::from_i32(0, ops))?;
        let anchor = if cell.kind == GridKind::Boxes { MSO_ANCHOR_TOP } else if is_header(cell) { MSO_ANCHOR_BOTTOM } else { MSO_ANCHOR_MIDDLE };
        frame.put_prop("VerticalAnchor", ComVariant::from_i32(anchor, ops))?;
        // As in `paint_new`.
        let live = Paint { text_rgb: u32::MAX, ..self.read_paint(shape)? };
        self.write_box(shape, cell, &live, &box_paint(cell, style, live.at, slide_rgb))
    }

    fn write_box(&self, shape: &ComDispatch, cell: &Cell, live: &Paint, new: &Paint) -> Result<(), HostError> {
        self.write_paint(shape, live, new)?;
        if is_header(cell) && live.fill != new.fill {
            // Seen through, and not without a fill: PowerPoint lets a click on an empty cell go through that.
            shape.get_dispatch("Fill")?.put_prop("Transparency", ComVariant::from_f32(1.0, self.app.ops()))?;
        }
        Ok(())
    }

    /// Paints the grids of the deck in another theme, or only these of the active slide. Returns how many changed.
    pub(crate) fn restyle_boxes(&self, look: Look, only: Option<&BTreeSet<String>>) -> Result<usize, HostError> {
        let slides = match only {
            Some(_) => vec![self.active_slide()?],
            None => self.slides()?.into_iter().map(|(_, slide)| slide).collect(),
        };
        let mut changed = 0;
        for slide in slides {
            let mut grids = BTreeSet::new();
            let slide_rgb = self.slide_rgb(&slide);
            for shape in self.items(&slide.get_dispatch("Shapes")?)? {
                let Some(cell) = self.tag_on(&shape, TAG_CELL).and_then(|json| Cell::read(&json)) else { continue };
                // Boxes from before the themes stay as they are, and so does what cannot be told from a change by hand.
                let Some(old) = cell.look.as_deref().map(Look::from_id).filter(|old| old.is_known()) else { continue };
                // In the same theme, a box can still need another color, as the slide may have one now.
                if only.is_some_and(|grids| !grids.contains(&cell.grid)) || (old == look && cell.slot.is_some()) {
                    continue;
                }
                let (was, now) = (old.style(), look.style());
                if let Some(state) = self.indicator_state(&shape).filter(|_| cell.slot.is_some()) {
                    if self.indicator_rgb(&shape, &state)? == symbol_rgb(was.card, was) {
                        self.recolor_indicator(&shape, symbol_rgb(now.card, now))?;
                    }
                } else {
                    let live = self.read_paint(&shape)?;
                    let (mut was, mut now) = (paint_then(&cell, was, &live, slide_rgb), box_paint(&cell, now, live.at, slide_rgb));
                    if live.fill == Some(bands(Some(old), slide_rgb)[0]) {
                        (was.fill, now.fill) = (live.fill, Some(bands(Some(look), slide_rgb)[0]));
                    }
                    let new = repaint(&live, &was, &now);
                    if old == look && new == live {
                        continue;
                    }
                    self.write_box(&shape, &cell, &live, &new)?;
                }
                grids.insert(cell.grid.clone());
                self.write_cell(&shape, &Cell { look: Some(look.id().into()), ..cell })?;
            }
            changed += grids.len();
        }
        Ok(changed)
    }

    /// Copies a box into the place after it, and the others make room. In a table, its whole row or column.
    pub fn add_next(&self, shape_id: u32, axis: usize) -> Result<(), HostError> {
        let mut board = self.board(&self.selection_snapshot()?)?;
        let Some(source) = board.boxes.iter().find(|b| b.id == shape_id && b.cell.slot.is_none()).cloned() else { return Ok(()) };
        self.edit_step(|| {
            self.adopt_all(&mut board);
            let (mut own, rest) = board.take_grid_of(source.id);
            let mut ids = Vec::new();
            for (from, cell) in open_place(&mut own, source.id, axis) {
                let copy = self.duplicate(&board.shapes[&from])?;
                let id = copy.get_u32("Id")?;
                if cell.kind == GridKind::Flow {
                    self.set_shape_text(&copy, &format!("Step {}", cell.place[0] + 1))?;
                }
                own.push(Live { id, now: cell.at, cell });
                board.shapes.insert(id, copy);
                for i in (0..board.symbols.len()).filter(|&i| board.homes[i] == Some(from)).collect::<Vec<_>>() {
                    let symbol = self.duplicate(&board.shapes[&board.symbols[i].id])?;
                    board.symbols.push(Live { id: symbol.get_u32("Id")?, ..board.symbols[i].clone() });
                    board.homes.push(Some(id));
                    board.shapes.insert(symbol.get_u32("Id")?, symbol);
                }
                ids.push(id);
            }
            board.boxes = [rest, own].concat();
            self.settle(&mut board, true)?;
            self.select_shapes(&ids)
        })?;
        forget_all_looks();
        Ok(())
    }

    fn duplicate(&self, shape: &ComDispatch) -> Result<ComDispatch, HostError> {
        let copies = dispatch(shape.call_method("Duplicate", &[])?, "Shape.Duplicate")?;
        dispatch(copies.call_get_with_args("Item", &[ComVariant::from_i32(1, self.app.ops())])?, "ShapeRange.Item")
    }

    /// Puts a symbol into a box, after those that are there.
    pub(crate) fn put_into_box(&self, symbol: &ComDispatch, owner: &ShapeSnapshot, shapes: &[ShapeSnapshot]) -> Result<(), HostError> {
        let Some(home) = cell(owner) else { return Ok(()) };
        let slots = shapes.iter().filter_map(cell).filter(|c| home.holds(c)).filter_map(|c| c.slot);
        let at = ["Left", "Top"].map(|start| symbol.get_f64(start).map(|start| (start, SYMBOL)));
        let [left, top] = at;
        self.write_cell(symbol, &Cell { slot: Some(slots.max().map_or(0, |last| last + 1)), want: [SYMBOL; 2], at: [left?, top?], symbols: 0, ..home })
    }

    /// Lets two selected boxes trade places in their grids. `false` when something else is selected.
    pub(crate) fn swap_boxes(&self, snap: &SelectionSnapshot) -> Result<bool, HostError> {
        let kind = |id: u32| snap.shapes.iter().find(|s| s.shape_id == id).and_then(cell).filter(|c| c.slot.is_none()).map(|c| c.kind);
        let [a, b] = object_ids(snap)[..] else { return Ok(false) };
        if kind(a).is_none() || kind(a) != kind(b) {
            return Ok(false);
        }
        let mut board = self.board(snap)?;
        self.edit_step(|| {
            self.adopt_all(&mut board);
            swap_places(&mut board.boxes, a, b);
            self.settle(&mut board, true).map(|_| ())
        })?;
        forget_all_looks();
        Ok(true)
    }

    pub(crate) fn adopt_all(&self, board: &mut Board) {
        board.homes = homes(&board.boxes, &board.symbols);
        let grids: BTreeSet<String> = board.boxes.iter().map(|b| b.cell.grid.clone()).collect();
        let mut done = Vec::new();
        for (i, grid) in grids.into_iter().enumerate() {
            let (mut own, rest): (Vec<Live>, Vec<Live>) = board.boxes.drain(..).partition(|b| b.cell.grid == grid);
            adopt(&mut own, &format!("{}.{i}", new_grid_name()));
            done.extend(own);
            board.boxes = rest;
        }
        board.boxes = done;
    }

    /// Puts every box where it belongs. Without `writes` it only finds out: true when a box would move.
    pub(crate) fn settle(&self, board: &mut Board, writes: bool) -> Result<bool, HostError> {
        let grids: BTreeSet<String> = board.boxes.iter().map(|b| b.cell.grid.clone()).collect();
        for grid in grids {
            let (mut own, rest): (Vec<Live>, Vec<Live>) = board.boxes.drain(..).partition(|b| b.cell.grid == grid);
            board.boxes = rest;
            let shape = |b: &Live| &board.shapes[&b.id];
            for b in &mut own {
                let symbols = board.homes.iter().filter(|home| **home == Some(b.id)).count();
                if symbols != b.cell.symbols {
                    if !writes {
                        return Ok(true);
                    }
                    let margin = b.cell.margins().0 + symbol_room(symbols);
                    shape(b).get_dispatch("TextFrame")?.put_prop("MarginRight", ComVariant::from_f32(margin as f32, self.app.ops()))?;
                    b.cell.symbols = symbols;
                }
            }
            let needs: Vec<f64> = own.iter().map(|b| self.text_width_need(shape(b), &b.cell)).collect::<Result<_, _>>()?;
            let mut is_squeezed = lay_out(&mut own, &needs, 0, board.slide.0);
            if writes {
                // How tall a text is depends on how wide its box is.
                own.iter().try_for_each(|b| self.put_span(shape(b), "Left", "Width", b.cell.at[0]))?;
            } else if own.iter().any(|b| differs(b, 0)) {
                return Ok(true);
            }
            let symbol_need = |b: &Live| if b.cell.symbols > 0 { SYMBOL + 2.0 * b.cell.margins().1 } else { 0.0 };
            let needs: Vec<f64> = own.iter().map(|b| Ok(self.text_height_need(shape(b))?.max(symbol_need(b)))).collect::<Result<_, HostError>>()?;
            is_squeezed |= lay_out(&mut own, &needs, 1, board.slide.1);
            if !writes && own.iter().any(|b| differs(b, 1)) {
                return Ok(true);
            }
            if writes {
                for b in &own {
                    self.put_span(shape(b), "Top", "Height", b.cell.at[1])?;
                    self.fit_shape(shape(b), &b.cell)?;
                    self.write_cell(shape(b), &b.cell)?;
                }
                self.shade_rows(&board.shapes, &own, false)?;
            }
            if is_squeezed {
                let bounds = |b: &Live| RectPt { left: b.cell.at[0].0, top: b.cell.at[1].0, width: b.cell.at[0].1, height: b.cell.at[1].1 };
                board.squeezed.push(union(&own.iter().map(bounds).collect::<Vec<_>>()));
            }
            own.iter_mut().for_each(|b| b.now = b.cell.at);
            board.boxes.extend(own);
        }
        place_symbols(&board.boxes, &mut board.symbols, &board.homes);
        for (symbol, home) in board.symbols.iter().zip(&board.homes) {
            let shape = &board.shapes[&symbol.id];
            let span = if home.is_some() { symbol.cell.at } else { symbol.now };
            if !writes {
                if home.is_none() || board.covered.contains(&symbol.id) || differs(symbol, 0) || differs(symbol, 1) {
                    return Ok(true);
                }
                continue;
            }
            self.put_span(shape, "Left", "Width", span[0])?;
            self.put_span(shape, "Top", "Height", span[1])?;
            if board.covered.contains(&symbol.id) {
                shape.call_method("ZOrder", &[ComVariant::from_i32(MSO_BRING_TO_FRONT, self.app.ops())])?;
            }
            if home.is_some() {
                self.write_cell(shape, &symbol.cell)?;
            } else {
                self.forget_cell(shape)?;
            }
        }
        if writes {
            self.stack_tables(&board.shapes, &board.boxes)?;
        }
        Ok(false)
    }

    /// Lifts the cells of the tables in a theme that lie under a right neighbor of another color.
    fn stack_tables(&self, shapes: &BTreeMap<u32, ComDispatch>, boxes: &[Live]) -> Result<(), HostError> {
        let mut tables: BTreeMap<&str, Vec<Live>> = BTreeMap::new();
        for b in boxes.iter().filter(|b| b.cell.kind == GridKind::Table && b.cell.look.is_some()) {
            tables.entry(&b.cell.grid).or_default().push(b.clone());
        }
        for cells in tables.into_values() {
            let stack = self.slide_stack(&self.active_slide()?)?;
            let fills = cells.iter().map(|c| Ok((c.id, self.fill_rgb(&shapes[&c.id])?))).collect::<Result<_, HostError>>()?;
            let lifted = cells_to_lift(&cells, &stack.iter().map(|s| s.0).collect::<Vec<_>>(), &fills);
            if lifted.is_empty() {
                continue;
            }
            let place = |shape: &ComDispatch| -> Result<RectPt, HostError> {
                Ok(RectPt { left: shape.get_f64("Left")?, top: shape.get_f64("Top")?, width: shape.get_f64("Width")?, height: shape.get_f64("Height")? })
            };
            let places = stack.iter().map(|(id, shape)| Ok((*id, place(shape)?))).collect::<Result<Vec<_>, HostError>>()?;
            for id in lifted.iter().chain(&riders(&lifted, &cells, &places)) {
                if let Some((_, shape)) = stack.iter().find(|s| s.0 == *id) {
                    shape.call_method("ZOrder", &[ComVariant::from_i32(MSO_BRING_TO_FRONT, self.app.ops())])?;
                }
            }
        }
        Ok(())
    }

    fn fill_rgb(&self, shape: &ComDispatch) -> Result<Option<u32>, HostError> {
        let fill = shape.get_dispatch("Fill")?;
        let rgb = ole_color_to_rgb(fill.get_dispatch("ForeColor")?.get_u32("RGB")?);
        Ok((fill.get_i32("Visible")? != 0).then_some(rgb))
    }

    /// Tips and round corners keep their size, whatever the size of the box.
    fn fit_shape(&self, shape: &ComDispatch, cell: &Cell) -> Result<(), HostError> {
        match cell.kind {
            GridKind::Flow => self.shape_step(shape, cell),
            // The user may have given it another shape.
            _ if cell.look.is_some() && shape.get_i32("AutoShapeType")? == MSO_SHAPE_ROUNDED => self.round_corners(shape, TILE_RADIUS, cell.at[0].1, cell.at[1].1),
            _ => Ok(()),
        }
    }

    /// The first step is flat on the left. Its tip stays as long however tall the step gets.
    fn shape_step(&self, shape: &ComDispatch, cell: &Cell) -> Result<(), HostError> {
        let ops = self.app.ops();
        let kind = if cell.place[0] == 0 { MSO_SHAPE_PENTAGON } else { MSO_SHAPE_CHEVRON };
        if shape.get_i32("AutoShapeType")? != kind {
            shape.put_prop("AutoShapeType", ComVariant::from_i32(kind, ops))?;
        }
        let tip = FLOW_TIP / cell.at[0].1.min(cell.at[1].1).max(1.0);
        shape.get_dispatch("Adjustments")?.put_item(1, ComVariant::from_f32(tip as f32, ops))?;
        let text = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.get_string("Text")?;
        match numbered(&text, cell.place[0]) {
            Some(text) => self.set_shape_text(shape, &text),
            None => Ok(()),
        }
    }

    /// Makes it a shape like any other.
    fn forget_cell(&self, shape: &ComDispatch) -> Result<(), HostError> {
        shape.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(TAG_CELL, self.app.ops())]).map(drop)
    }

    fn write_cell(&self, shape: &ComDispatch, cell: &Cell) -> Result<(), HostError> {
        let json = serde_json::to_string(cell).map_err(|e| HostError::Internal(e.to_string()))?;
        self.set_tag(shape, TAG_CELL, &json)
    }

    fn put_span(&self, shape: &ComDispatch, start: &str, size: &str, span: (f64, f64)) -> Result<(), HostError> {
        for (prop, value) in [(size, span.1), (start, span.0)] {
            if (shape.get_f64(prop)? - value).abs() > 0.01 {
                shape.put_prop(prop, ComVariant::from_f32(value as f32, self.app.ops()))?;
            }
        }
        Ok(())
    }

    fn text_width_need(&self, shape: &ComDispatch, cell: &Cell) -> Result<f64, HostError> {
        let (text, size) = self.text_and_size(shape)?;
        Ok(width_need(&text, size, cell) + symbol_room(cell.symbols))
    }

    fn text_and_size(&self, shape: &ComDispatch) -> Result<(String, f64), HostError> {
        let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        // A text in several sizes says it has none.
        let size = range.get_dispatch("Font")?.get_f64("Size").ok().filter(|size| *size > 0.0).unwrap_or(FONT_SIZE_PT);
        Ok((range.get_string("Text")?, size))
    }

    fn text_height_need(&self, shape: &ComDispatch) -> Result<f64, HostError> {
        let frame = shape.get_dispatch("TextFrame")?;
        if frame.get_i32("HasText")? == 0 {
            return Ok(0.0);
        }
        Ok(frame.get_dispatch("TextRange")?.get_f64("BoundHeight")? + frame.get_f64("MarginTop")? + frame.get_f64("MarginBottom")?)
    }

    fn text_look(&self, shape: &ComDispatch) -> Result<TextLook, HostError> {
        let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        let newer = shape.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
        // PowerPoint gives no usable size for a text in several sizes.
        let size = range.get_dispatch("Font")?.get_f64("Size").ok().filter(|size| *size > 0.0);
        let numbers = |of: &ComDispatch, names: &[&str]| -> Vec<Option<f64>> { names.iter().map(|name| of.get_f64(name).ok()).collect() };
        let rgb = |of: &ComDispatch, name: &str| of.get_dispatch(name).and_then(|color| color.get_u32("RGB")).ok();
        let run = |part: &ComDispatch| -> Result<String, HostError> {
            let font = part.get_dispatch("Font")?;
            let click = part.get_dispatch("ActionSettings").and_then(|a| dispatch(a.call_get_with_args("Item", &[ComVariant::from_i32(1, self.app.ops())])?, "ActionSettings.Item"));
            let flags = numbers(&font, &["Bold", "Italic", "Underline", "BaselineOffset", "Shadow", "Emboss"]);
            let link = click.and_then(|click| click.get_i32("Action")).ok();
            Ok(format!("{:?}", (font.get_string("Name").ok(), size.is_none().then(|| font.get_f64("Size").ok()), flags, rgb(&font, "Color"), link)))
        };
        let newer_run = |part: &ComDispatch| -> Result<String, HostError> {
            let font = part.get_dispatch("Font")?;
            Ok(format!("{:?}", (numbers(&font, &["Strike", "Allcaps", "Smallcaps", "Spacing"]), rgb(&font, "Highlight"))))
        };
        // In the older TextRange the bullet always is that of the last paragraph.
        let paragraph = |part: &ComDispatch| -> Result<String, HostError> {
            let format = part.get_dispatch("ParagraphFormat")?;
            let lines = numbers(&format, &["Alignment", "SpaceWithin", "SpaceBefore", "SpaceAfter"]);
            Ok(format!("{:?}", (lines, numbers(&format.get_dispatch("Bullet")?, &["Visible", "Type", "Character"]), format.get_i32("IndentLevel").ok())))
        };
        let parts = [self.pieces(&range, "Runs", run)?, self.pieces(&newer, "Runs", newer_run)?, self.pieces(&newer, "Paragraphs", paragraph)?];
        Ok(TextLook::new(parts, size))
    }

    /// The length and the look of each piece of a text. An empty text is one piece.
    fn pieces(&self, range: &ComDispatch, kind: &'static str, look: impl Fn(&ComDispatch) -> Result<String, HostError>) -> Result<Vec<(usize, String)>, HostError> {
        let get = |args: &[ComVariant]| dispatch(range.call_get_with_args(kind, args)?, kind);
        let count = get(&[])?.get_i32("Count")?;
        let piece = |i: i32| {
            let part = if i == 0 { range.clone() } else { get(&[ComVariant::from_i32(i, self.app.ops())])? };
            Ok((part.get_string("Text")?.chars().count(), look(&part)?))
        };
        (count.min(1)..=count).map(piece).collect()
    }

    /// Lets the other boxes follow after PowerPoint moved, resized, deleted or filled one of them.
    pub fn follow_boxes(&self, snap: &SelectionSnapshot) -> Result<(), HostError> {
        // The slides of another deck have the same numbers.
        let deck = self.deck_path()?;
        COPIES.with_borrow_mut(|copies| if copies.deck != deck { *copies = Copies { deck, ..Copies::default() } });
        // With the cursor still in the text, more may come.
        if snap.selection_kind == SelectionKind::Text {
            SEEN.with_borrow_mut(|seen| seen.note_typing(snap));
            return Ok(());
        }
        let mut seen = SEEN.take();
        if seen.slide != snap.active_slide_id {
            seen = Seen { slide: snap.active_slide_id, known: seen.known, ..Seen::default() };
        }
        let is_calm = seen.calm.as_ref().is_some_and(|(shapes, _)| *shapes == snap.shapes);
        // Seen twice in the same place: the drag or the held arrow key is over.
        let is_resting = seen.last == snap.shapes;
        if is_calm || !is_resting {
            seen.last = snap.shapes.clone();
            SEEN.set(seen);
            return Ok(());
        }
        let result = self.follow_resting(&mut seen, snap);
        SEEN.set(seen);
        let Some((was, gone, owners)) = result? else { return Ok(()) };
        let wanted: Vec<ShapeSnapshot> = snap.shapes.iter().filter(|s| cell(s).is_some()).cloned().collect();
        self.take_over(snap, was, owners, move |host| host.edit_step(|| host.redo_boxes(&wanted, &gone)))
    }

    /// The slide to go back to, if known, what was deleted since, and the grids to lay out again. `None` when there is
    /// nothing to do.
    fn follow_resting(&self, seen: &mut Seen, snap: &SelectionSnapshot) -> Result<Option<(Option<Vec<ShapeSnapshot>>, Vec<u32>, Vec<String>)>, HostError> {
        let boxes = live_boxes(&snap.shapes);
        if boxes.is_empty() {
            seen.squeezed.clear();
            seen.calm = Some((snap.shapes.clone(), BTreeMap::new()));
            return Ok(None);
        }
        let mut board = self.board(snap)?;
        self.adopt_all(&mut board);
        // Copies keep the place they had; the others only when none before them is gone.
        let has_new_place = |b: &Live| !is_new_copy(b.id) && boxes.iter().any(|old| old.id == b.id && old.cell.place != b.cell.place);
        let changes = board.boxes.iter().any(has_new_place) || self.settle(&mut board, false)?;
        seen.squeezed = board.squeezed;
        let looks: BTreeMap<u32, TextLook> =
            boxes.iter().filter(|b| b.cell.slot.is_none()).filter_map(|b| Some((b.id, self.text_look(board.shapes.get(&b.id)?).ok()?))).collect();
        let state = state(snap.active_slide_id, &snap.shapes, &looks);
        if !changes || seen.known.contains(&state) {
            seen.calm = Some((snap.shapes.clone(), looks));
            return Ok(None);
        }
        let was = seen.calm.take().and_then(|(shapes, before)| {
            let now = |s: &ShapeSnapshot| snap.shapes.iter().find(|now| now.shape_id == s.shape_id);
            let is_lost = |s: &ShapeSnapshot| now(s).is_some_and(|now| !can_redo(s, now, [before.get(&s.shape_id), looks.get(&s.shape_id)]));
            (keeps_order(&shapes, &snap.shapes) && !shapes.iter().any(|s| cell(s).is_some() && is_lost(s))).then_some(shapes)
        });
        seen.known.push(state);
        // One that is only hidden is still there.
        let mut gone = gone(was.as_deref().unwrap_or_default(), &snap.shapes);
        gone.retain(|id| !board.shapes.contains_key(id) || snap.shapes.iter().any(|s| s.shape_id == *id));
        let grids: BTreeSet<String> = snap.shapes.iter().chain(was.iter().flatten()).filter_map(cell).map(|c| c.grid).collect();
        Ok(Some((was, gone, grids.into_iter().collect())))
    }

    /// Makes PowerPoint's change again, if it was undone, and lays the grids out around it.
    fn redo_boxes(&self, wanted: &[ShapeSnapshot], gone: &[u32]) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        // Once undone, PowerPoint's own change cannot be met again by undoing. The user may still make it once more.
        if wanted.iter().any(|want| !snap.shapes.contains(want)) {
            SEEN.with_borrow_mut(|seen| seen.known.pop());
        }
        let mut board = self.board(&snap)?;
        for id in gone {
            if let Some(shape) = board.shapes.remove(id) {
                shape.call_method("Delete", &[])?;
            }
        }
        board.boxes.retain(|b| !gone.contains(&b.id));
        board.symbols.retain(|b| !gone.contains(&b.id));
        for b in board.boxes.iter_mut().chain(&mut board.symbols) {
            let Some(want) = wanted.iter().find(|s| s.shape_id == b.id) else { continue };
            b.now = spans(&want.bounds_pt);
            if b.cell.slot.is_some() {
                continue;
            }
            let shape = &board.shapes[&b.id];
            let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
            if range.get_string("Text")? != want.text.as_deref().unwrap_or("") {
                self.set_shape_text(shape, want.text.as_deref().unwrap_or(""))?;
            }
            let font = range.get_dispatch("Font")?;
            if let Some(size) = want.font_size_pt.filter(|size| *size > 0.0 && font.get_f64("Size").ok() != Some(*size)) {
                font.put_prop("Size", ComVariant::from_f32(size as f32, self.app.ops()))?;
            }
        }
        self.adopt_all(&mut board);
        self.settle(&mut board, true).map(|_| ())
    }
}

/// How the text of a box looks.
#[derive(Clone, Debug, PartialEq)]
struct TextLook {
    /// Length and format of each run, of each run as the newer text object of PowerPoint sees it, and of each paragraph.
    parts: [Vec<(usize, String)>; 3],
    /// `None` when the runs differ in size.
    size: Option<f64>,
}

impl TextLook {
    /// PowerPoint also starts a run where the spelling check marked something.
    fn new(parts: [Vec<(usize, String)>; 3], size: Option<f64>) -> TextLook {
        let join = |parts: Vec<(usize, String)>| {
            let mut joined: Vec<(usize, String)> = Vec::new();
            for (length, look) in parts {
                match joined.last_mut().filter(|last| last.1 == look) {
                    Some(last) => last.0 += length,
                    None => joined.push((length, look)),
                }
            }
            joined
        };
        TextLook { parts: parts.map(join), size }
    }
}

/// Whether the box as it is now comes back when PowerPoint's changes are undone and only its place, its words and one
/// font size for all of them are filled in again.
fn can_redo(was: &ShapeSnapshot, now: &ShapeSnapshot, looks: [Option<&TextLook>; 2]) -> bool {
    if cell(was).is_some_and(|c| c.slot.is_some()) {
        return ShapeSnapshot { bounds_pt: now.bounds_pt, z_order: now.z_order, ..was.clone() } == *now;
    }
    let [Some(old), Some(new)] = looks else { return false };
    let filled_in = ShapeSnapshot {
        bounds_pt: now.bounds_pt,
        has_text: now.has_text,
        text: now.text.clone(),
        font_size_pt: now.font_size_pt,
        z_order: now.z_order,
        ..was.clone()
    };
    // Words typed again all get the format of the first run.
    let is_alike = |look: &TextLook| look.parts.iter().zip(&old.parts).all(|(parts, old)| parts.iter().all(|part| part.1 == old[0].1));
    filled_in == *now && if was.text == now.text { old.parts == new.parts } else { is_alike(old) && is_alike(new) }
}

/// The boxes that were deleted with the symbols in them, and the symbols deleted from the others.
fn gone(was: &[ShapeSnapshot], now: &[ShapeSnapshot]) -> Vec<u32> {
    let is_gone = |s: &ShapeSnapshot| now.iter().all(|n| n.shape_id != s.shape_id);
    let cells = || was.iter().filter_map(|s| Some((s, cell(s)?)));
    let boxes: Vec<Cell> = cells().filter(|(s, c)| c.slot.is_none() && is_gone(s)).map(|(_, c)| c).collect();
    cells().filter(|(s, c)| is_gone(s) || boxes.iter().any(|b| b.holds(c))).map(|(s, _)| s.shape_id).collect()
}

/// Whether the shapes still there lie on top of each other as before.
fn keeps_order(was: &[ShapeSnapshot], now: &[ShapeSnapshot]) -> bool {
    let shared = |shapes: &[ShapeSnapshot], other: &[ShapeSnapshot]| -> Vec<u32> {
        shapes.iter().map(|s| s.shape_id).filter(|id| other.iter().any(|o| o.shape_id == *id)).collect()
    };
    shared(was, now) == shared(now, was)
}

/// The cells of one table that have to come to the front, the first one first, so that each lies above one of another color
/// to its right, whose round corners would cut into it. All others stay as they are: a screen reader reads from back to
/// front. `stack` has the ids on the slide in that order.
fn cells_to_lift(cells: &[Live], stack: &[u32], fills: &BTreeMap<u32, Option<u32>>) -> Vec<u32> {
    let height = |id: u32| stack.iter().position(|s| *s == id);
    let mut rows: BTreeMap<usize, Vec<&Live>> = BTreeMap::new();
    cells.iter().for_each(|c| rows.entry(c.cell.place[1]).or_default().push(c));
    let mut lifted = Vec::new();
    for mut row in rows.into_values() {
        row.sort_by_key(|c| c.cell.place[0]);
        for pair in row.windows(2).rev() {
            let [left, right] = [pair[0].id, pair[1].id];
            if fills[&left] != fills[&right] && (height(left) < height(right) || lifted.contains(&right)) {
                lifted.push(left);
            }
        }
    }
    lifted
}

/// What lies on these shapes and has to come along when they are lifted, or it would be hidden.
fn riders(lifted: &[u32], cells: &[Live], stack: &[(u32, RectPt)]) -> Vec<u32> {
    let touches = |a: &RectPt, b: &RectPt| a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height;
    let (mut moved, mut riders): (Vec<RectPt>, Vec<u32>) = Default::default();
    for (id, at) in stack {
        if lifted.contains(id) {
            moved.push(*at);
        } else if cells.iter().all(|c| c.id != *id) && moved.iter().any(|below| touches(below, at)) {
            moved.push(*at);
            riders.push(*id);
        }
    }
    riders
}

/// Whether the box is somewhere else than it should be.
fn differs(b: &Live, axis: usize) -> bool {
    let ((start, size), (want, want_size)) = (b.now[axis], b.cell.at[axis]);
    (start - want).abs() > 0.5 || (size - want_size).abs() > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_without_a_name_are_numbered_from_left_to_right() {
        assert_eq!(numbered("Step 2", 4).as_deref(), Some("Step 5"));
        assert_eq!(numbered("Step 5", 4), None, "already right");
        for own in ["", "Pilot", "Step two", "Step 2 of 5", "Step 2\rBuild"] {
            assert_eq!(numbered(own, 4), None, "{own:?} belongs to the user");
        }
    }

    #[test]
    fn a_new_table_stands_between_title_and_source() {
        let cells = new_cells(GridKind::Table, Look::HOUSE, (960.0, 540.0));
        let all = union(&cells.iter().map(frame_of).collect::<Vec<_>>());
        assert_eq!((cells.len(), all.left, all.left + all.width), (12, 44.0, 916.0), "as wide as the title");
        assert!(all.top >= 126.0 && all.top + all.height <= 496.0, "{all:?}");
        let small = new_cells(GridKind::Table, Look::HOUSE, (720.0, 540.0));
        let all = union(&small.iter().map(frame_of).collect::<Vec<_>>());
        assert!(all.left >= 36.0 && all.left + all.width <= 684.0, "{all:?}");
    }

    #[test]
    fn a_cell_of_a_table_lies_above_a_right_neighbor_of_another_color() {
        // Row by row from the left, so ids 1 to 3 are the header, 4 to 6 the first row.
        let cells: Vec<Live> = (1..).zip(new_cells(GridKind::Table, Look::HOUSE, (960.0, 540.0))).map(|(id, cell)| Live { id, now: cell.at, cell }).collect();
        let two = &cells[..6];
        let lift = |tiles: &[u32], stack: &[u32]| cells_to_lift(two, stack, &two.iter().map(|c| (c.id, Some(u32::from(tiles.contains(&c.id))))).collect());
        assert!(lift(&[], &[1, 2, 3, 4, 5, 6]).is_empty(), "a plain table is read from left to right");
        assert_eq!(lift(&[4], &[1, 2, 3, 4, 5, 6]), [4], "only the tile, and not the other rows");
        assert_eq!(lift(&[5], &[1, 2, 3, 4, 5, 6]), [5, 4], "the one to the left of a tile lies above it too");
        assert_eq!(lift(&[6], &[1, 2, 3, 4, 5, 6]), [5]);
        assert_eq!(lift(&[2, 3], &[1, 2, 3, 4, 5, 6]), [1], "two tiles of one color are like one");
        assert!(lift(&[5], &[6, 3, 70, 5, 2, 71, 1, 4]).is_empty(), "right already, whatever is in between");
        assert_eq!(lift(&[2], &[3, 1, 6, 5, 4, 2]), [1], "a new cell in the middle goes below its left neighbor");
    }

    #[test]
    fn what_lies_on_a_lifted_cell_comes_along() {
        let cells: Vec<Live> = (1..).zip(new_cells(GridKind::Table, Look::HOUSE, (960.0, 540.0))).take(6).map(|(id, cell)| Live { id, now: cell.at, cell }).collect();
        let at = |id: u32| frame_of(&cells[id as usize - 1].cell);
        let on = |id: u32| RectPt { left: at(id).left + 40.0, top: at(id).top + 4.0, width: 20.0, height: 20.0 };
        let far = RectPt { left: 900.0, top: 500.0, width: 20.0, height: 20.0 };
        let mark = RectPt { left: on(4).left + 15.0, top: on(4).top, width: 200.0, height: 300.0 };
        let stack = [(20, on(4)), (1, at(1)), (2, at(2)), (3, at(3)), (4, at(4)), (5, at(5)), (6, at(6)), (21, on(4)), (22, on(6)), (23, far), (24, mark)];
        assert_eq!(riders(&[5, 4], &cells, &stack), [21, 24], "the symbol and the mark over it, in their order; not what is below, on another cell or far away");
        assert!(riders(&[], &cells, &stack).is_empty());
    }

    #[test]
    fn the_table_of_a_slide_of_three_columns_is_a_new_table() {
        let at = RectPt { left: 44.0, top: 140.0, width: 872.0, height: 346.0 };
        let places = |cells: Vec<Cell>| cells.into_iter().map(|c| (c.place, c.at.map(|(start, size)| ((start * 1e6).round(), (size * 1e6).round())))).collect::<Vec<_>>();
        assert_eq!(places(room_for_table(Look::HOUSE, at, (960.0, 540.0), &[1.0; 3], 4)), places(new_cells(GridKind::Table, Look::HOUSE, (960.0, 540.0))));
        let wide = room_for_table(Look::HOUSE, at, (960.0, 540.0), &[2.0, 1.0, 1.0, 1.0], 6);
        let all = union(&wide.iter().map(frame_of).collect::<Vec<_>>());
        assert!((all.left - 44.0).abs() < 0.01 && (all.width - 872.0).abs() < 0.01 && wide.len() == 24, "{all:?}");
        assert!((wide[0].at[0].1 - 2.0 * wide[1].at[0].1).abs() < 0.01, "{wide:?}");
    }

    #[test]
    fn a_table_fills_the_place_a_new_slide_gives_it() {
        for slide in [(960.0, 540.0), (720.0, 540.0), (720.0, 405.0)] {
            let (x, y) = (slide.0 / 960.0, slide.1 / 540.0);
            let at = RectPt { left: 44.0 * x, top: 140.0 * y, width: 872.0 * x, height: 346.0 * y };
            let cells = room_for_table(Look::HOUSE, at, slide, &[1.0; 3], 4);
            let all = union(&cells.iter().map(frame_of).collect::<Vec<_>>());
            assert!([all.left - at.left, all.top - at.top, all.width - at.width].iter().all(|d| d.abs() < 0.01), "{all:?} for {at:?}");
            // On 405 pt of height, the margin at the foot of a grid starts a little above the end of the place.
            assert!((at.height - 4.0..=at.height + 0.01).contains(&all.height), "{all:?} for {at:?}");
            // What the first look at the slide does.
            let mut boxes: Vec<Live> = cells.iter().map(|cell| Live { id: 0, now: cell.at, cell: cell.clone() }).collect();
            let needs = vec![0.0; boxes.len()];
            lay_out(&mut boxes, &needs, 0, slide.0);
            lay_out(&mut boxes, &needs, 1, slide.1);
            for (b, cell) in boxes.iter().zip(&cells) {
                assert!([0, 1].iter().all(|&i| (b.cell.at[i].0 - cell.at[i].0).abs() < 0.01 && (b.cell.at[i].1 - cell.at[i].1).abs() < 0.01), "{slide:?}: {:?} to {:?}", cell.at, b.cell.at);
            }
        }
    }

    #[test]
    fn every_box_can_be_read_in_every_theme() {
        let at = RectPt { left: 0.0, top: 0.0, width: 1.0, height: 1.0 };
        for look in Look::ALL {
            let s = look.style();
            for kind in [GridKind::Flow, GridKind::Boxes, GridKind::Table] {
                for cell in new_cells(kind, look, (960.0, 540.0)) {
                    for slide in [None, Some(0xFFFFFF), Some(s.card)] {
                        let paint = box_paint(&cell, s, at, slide);
                        let around = slide.unwrap_or(s.ground);
                        let ground = if is_header(&cell) { around } else { paint.fill.unwrap() };
                        assert!(is_header(&cell) || ground != around, "{} {kind:?} on {around:06X}", s.name);
                        assert!(contrast_ratio(paint.text_rgb, ground) >= 4.5, "{} {kind:?} {:?} on {around:06X}", s.name, cell.place);
                        assert!(contrast_ratio(symbol_rgb(ground, s), ground) >= 3.0, "{} {kind:?} {:?} on {around:06X}", s.name, cell.place);
                    }
                }
            }
            for slide in [None, Some(0xFFFFFF), Some(s.card)] {
                let [band, plain, _] = bands(Some(look), slide);
                assert_eq!(Some(plain), box_paint(&new_cells(GridKind::Boxes, look, (960.0, 540.0))[0], s, at, slide).fill);
                assert!(contrast_ratio(s.ink, band) >= 4.5 && contrast_ratio(band, plain) > 1.05, "{}", s.name);
            }
        }
        assert_eq!(symbol_rgb(0x1B365D, Look::HOUSE.style()), Look::HOUSE.style().tile[3], "on a navy header from before the themes");
    }

    #[test]
    fn a_box_made_on_a_slide_of_another_color_is_still_known_as_ours() {
        const WHITE: Option<u32> = Some(0xFFFFFF);
        let at = RectPt { left: 0.0, top: 0.0, width: 1.0, height: 1.0 };
        for (look, kind) in Look::ALL.into_iter().flat_map(|look| [GridKind::Flow, GridKind::Boxes, GridKind::Table].map(|kind| (look, kind))) {
            let s = look.style();
            for cell in new_cells(kind, look, (960.0, 540.0)) {
                for then in [None, WHITE, Some(s.card)] {
                    let live = box_paint(&cell, s, at, then);
                    let new = |now: Look| {
                        let ground = Some(now.style().ground);
                        repaint(&live, &paint_then(&cell, s, &live, ground), &box_paint(&cell, now.style(), at, ground))
                    };
                    for now in [look, Look::SLATE, Look::HOUSE] {
                        assert_eq!(new(now), box_paint(&cell, now.style(), at, None), "{} {kind:?} {:?} on {then:06X?}, now {}", s.name, cell.place, now.style().name);
                    }
                }
                let by_hand = Paint { fill: Some(0x123456), text_rgb: 0x654321, ..box_paint(&cell, s, at, None) };
                let new = repaint(&by_hand, &paint_then(&cell, s, &by_hand, WHITE), &box_paint(&cell, Look::SLATE.style(), at, WHITE));
                assert_eq!((new.fill, new.text_rgb), (by_hand.fill, by_hand.text_rgb));
            }
        }
    }

    #[test]
    fn the_longest_word_sets_the_narrowest_width() {
        let width_need = |text: &str, size: f64, kind| width_need(text, size, &new_cells(kind, Look::HOUSE, (960.0, 540.0))[0]);
        let boxes = |text| width_need(text, 14.0, GridKind::Boxes);
        assert_eq!(boxes("a bb implementation"), boxes("implementation\rof it"));
        assert!(boxes("implementation") > boxes("implement"));
        assert!(width_need("Build", 14.0, GridKind::Flow) > boxes("Build"), "text keeps out of the tip and the notch");
        assert!(width_need("Implementation", 14.0, GridKind::Flow) < 160.0, "a usual word fits a new step");
        assert!(boxes("") > 0.0);
    }

    #[test]
    fn a_change_that_would_not_come_back_is_never_undone() {
        let bounds_pt = RectPt { left: 0.0, top: 0.0, width: 160.0, height: 60.0 };
        let was = ShapeSnapshot {
            shape_id: 1,
            name: "Box".into(),
            bounds_pt,
            z_order: 1,
            fill_rgb: Some(1),
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: Some("Aptos".into()),
            font_size_pt: Some(14.0),
            has_text: true,
            text: Some("Build".into()),
            tags: Vec::new(),
        };
        let parts = |runs: &[(usize, &str)]| -> Vec<(usize, String)> { runs.iter().map(|r| (r.0, r.1.to_string())).collect() };
        let look = |runs: &[(usize, &str)]| TextLook::new([parts(runs), parts(&[(5, "")]), parts(&[(5, "left")])], Some(14.0));
        let plain = look(&[(5, "plain")]);
        let bulleted = |lines: &[(usize, &str)]| TextLook::new([parts(&[(5, "plain")]), parts(&[(5, "")]), parts(lines)], Some(14.0));
        let moved = ShapeSnapshot { bounds_pt: RectPt { left: 9.0, ..bounds_pt }, ..was.clone() };
        let typed = ShapeSnapshot { text: Some("Build it".into()), ..was.clone() };
        assert!(can_redo(&was, &moved, [Some(&plain); 2]));
        assert!(can_redo(&was, &typed, [Some(&plain), Some(&look(&[(4, "plain"), (4, "plain")]))]));

        let bigger = ShapeSnapshot { font_size_pt: Some(20.0), ..was.clone() };
        assert!(can_redo(&was, &bigger, [Some(&plain), Some(&TextLook { size: Some(20.0), ..plain.clone() })]), "one font size for all is filled in too");
        let mixed = TextLook { size: None, ..look(&[(2, "14 pt"), (3, "20 pt")]) };
        assert!(!can_redo(&was, &bigger, [Some(&plain), Some(&mixed)]), "only one word got bigger");
        assert!(!can_redo(&was, &ShapeSnapshot { fill_rgb: Some(2), ..typed.clone() }, [Some(&plain); 2]), "a new color");
        let (front, back) = (look(&[(2, "bold"), (3, "plain")]), look(&[(3, "plain"), (2, "bold")]));
        assert!(can_redo(&was, &moved, [Some(&front); 2]), "a move keeps mixed text");
        assert!(!can_redo(&was, &moved, [Some(&front), Some(&back)]), "another word is bold");
        assert!(!can_redo(&was, &typed, [Some(&front); 2]), "typing it again would make it all alike");
        assert!(!can_redo(&was, &moved, [Some(&plain), None]), "not known");
        let struck = TextLook::new([parts(&[(5, "plain")]), parts(&[(2, "struck"), (3, "")]), parts(&[(5, "left")])], Some(14.0));
        assert!(can_redo(&was, &moved, [Some(&struck); 2]) && !can_redo(&was, &typed, [Some(&struck); 2]), "typing it again would lose that too");
        assert!(!can_redo(&was, &typed, [Some(&plain), Some(&struck)]), "done last, so the first undo would take it back");
        let one_bullet = bulleted(&[(3, "bullet"), (2, "left")]);
        assert!(!can_redo(&was, &typed, [Some(&one_bullet); 2]), "or both lines would get one");
        assert!(can_redo(&was, &moved, [Some(&plain), Some(&look(&[(2, "plain"), (3, "plain")]))]), "the spelling check cuts the text up");

        let looks = |look: &TextLook| BTreeMap::from([(1, look.clone())]);
        let bigger = TextLook { size: Some(20.0), ..plain.clone() };
        assert_eq!(state(1, &[was.clone()], &looks(&plain)), state(1, &[was.clone()], &looks(&plain)));
        assert_ne!(state(1, &[was.clone()], &looks(&plain)), state(1, &[was.clone()], &looks(&bigger)), "the text needs more room");

        let tagged = |shape_id, place: usize, slot| {
            let cell = Cell { grid: "g1".into(), kind: GridKind::Boxes, place: [place, 0], slot, want: [1.0; 2], at: [(0.0, 1.0); 2], symbols: 0, look: None };
            ShapeSnapshot { shape_id, tags: vec![(TAG_CELL.into(), serde_json::to_string(&cell).unwrap())], ..was.clone() }
        };
        let ball = tagged(1, 0, Some(0));
        let ball_moved = ShapeSnapshot { bounds_pt: moved.bounds_pt, ..ball.clone() };
        assert!(can_redo(&ball, &ball_moved, [None; 2]), "a ball has no text that could get lost");
        assert!(!can_redo(&ball, &ShapeSnapshot { fill_rgb: Some(2), ..ball_moved }, [None; 2]));

        // The same three again as a copy, made by PowerPoint a bit further down.
        let mut slide: Vec<ShapeSnapshot> = [tagged(1, 0, None), tagged(2, 0, Some(0)), tagged(3, 1, None)].into();
        let copy = |s: &ShapeSnapshot| ShapeSnapshot { shape_id: s.shape_id + 10, bounds_pt: RectPt { top: 12.0, ..s.bounds_pt }, ..s.clone() };
        slide.extend(slide.clone().iter().map(copy));
        name_copies(1, &mut slide);
        let grids: Vec<String> = slide.iter().map(|s| cell(s).unwrap().grid).collect();
        assert_eq!(grids, ["g1", "g1", "g1", "g1.11", "g1.11", "g1.11"]);
        assert_eq!(gone(&slide, &slide[1..]), [1, 2], "not the symbol in the copy of that box");
        assert_eq!(gone(&slide, &[&slide[..3], &slide[4..]].concat()), [11, 12], "nor the one in the original");

        let typing_in = |shape_id| {
            let snap = SelectionSnapshot {
                active_slide_id: 1,
                active_slide_index: 1,
                zoom_percent: 100.0,
                selection_kind: SelectionKind::Text,
                selected_shape_ids: vec![shape_id],
                shapes: vec![tagged(1, 0, None), ShapeSnapshot { shape_id: 5, ..was.clone() }],
            };
            let mut seen = Seen { calm: Some((snap.shapes.clone(), BTreeMap::new())), ..Seen::default() };
            seen.note_typing(&snap);
            seen.calm.is_some()
        };
        assert_eq!([1, 5, 99].map(typing_in), [true, false, false], "in a box, in another text, in the notes");

        let all = [tagged(1, 0, None), tagged(2, 0, Some(0)), tagged(3, 1, None), tagged(4, 1, Some(0)), ShapeSnapshot { shape_id: 5, ..was.clone() }];
        assert_eq!(gone(&all, &all[1..4]), [1, 2], "a deleted box takes its symbol along, another shape is not ours");
        assert_eq!(gone(&all, &all[..3]), [4], "a symbol goes alone");
        assert!(gone(&all, &all).is_empty());

        let at = |shape_id, z_order| ShapeSnapshot { shape_id, z_order, ..was.clone() };
        let three = [at(1, 1), at(2, 2), at(3, 3)];
        assert!(can_redo(&three[2], &at(3, 2), [Some(&plain); 2]), "a box below it was deleted");
        assert!(keeps_order(&three, &[at(1, 1), at(3, 2)]));
        assert!(!keeps_order(&three, &[at(1, 1), at(3, 2), at(2, 3)]), "brought to the front");
    }

    #[test]
    fn new_grid_names_never_collide() {
        let names: BTreeSet<String> = (0..64).map(|_| new_grid_name()).collect();
        assert_eq!(names.len(), 64);
        assert!(names.iter().all(|name| name.starts_with('g') && name.contains('_')));
    }
}
