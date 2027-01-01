//! Colors of the deck and their tints, on shapes: the full color is PowerPoint's own theme color, a tint is mixed here.

use crate::arrange::{object_ids, tag};
use crate::chart_host::ChartContextPayload;
use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::{dispatch, symbols_of};
use crate::host::MacPowerPointHost;
use crate::layout::MSO_GROUP;
use cc_charts::palette::{contrast_ratio, text_on};
use cc_charts::tint::{deck_colors, is_hard_to_see, tinted, DeckColor, Tint, OWN, SLOTS, STEPS};
use cc_office_com::{HostError, RectPt, SelectionSnapshot, ShapeHandle};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// How the tint of a shape was made, see [`Made`].
// lean: a tint follows our Theme button only, not PowerPoint's Design tab, nor the theme of another deck it is pasted
// into; use ObjectThemeColor and Brightness if that is missed more than the quiet colors of the drawings.
const TAG_TINT: &str = "CC_TINT";
const BACKGROUND_1: i32 = 14;
const MSO_FILL_SOLID: i32 = 1;

/// What a deck mixes its colors from, on one slide.
#[derive(Debug, PartialEq)]
pub(crate) struct DeckTheme {
    /// By their number in PowerPoint.
    pub colors: Vec<(u8, u32)>,
    /// Of the slide, or of the theme where a photo or a gradient is behind everything.
    pub ground: u32,
}

/// What a tint is mixed from: a color of the deck, or another one that the shape had.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Base {
    Slot(u8),
    Rgb(u32),
}

/// It counts as long as the fill still has the color we gave.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Made {
    base: Base,
    pct: u8,
    rgb: u32,
}

/// The fill of a selected shape.
struct Fill {
    rgb: u32,
    tint: Option<Tint>,
}

/// What the row of colors shows for the selection.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub(crate) struct ColorContext {
    pub deck_colors: Vec<DeckColor>,
    pub ground_rgb: Option<u32>,
    pub tint: Option<Picked>,
    /// One line under the strip.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Picked {
    /// Without a percent when several shapes have one color in different tints.
    One { slot: u8, pct: Option<u8> },
    /// "different"
    Several(&'static str),
}

/// The slide, what is selected, every fill, and how many edits of ours there were.
type Seen = (u32, Vec<u32>, Vec<Option<u32>>, usize);

thread_local!(static SEEN: RefCell<Option<(Seen, ColorContext)>> = const { RefCell::new(None) });

impl DeckTheme {
    fn color(&self, slot: u8) -> Option<u32> {
        self.colors.iter().find(|(known, _)| *known == slot).map(|(_, rgb)| *rgb)
    }

    fn mix(&self, base: Base, pct: u8) -> Option<u32> {
        let full = match base {
            Base::Slot(slot) => self.color(slot)?,
            Base::Rgb(rgb) => rgb,
        };
        Some(tinted(full, pct, self.ground))
    }
}

/// What a tag says about a fill, unless somebody painted it since, or the tag is none of ours.
fn made_of(tag: &str, fill: u32) -> Option<Made> {
    let made: Made = serde_json::from_str(tag).ok()?;
    let slot = if let Base::Slot(slot) = made.base { Some(slot) } else { None };
    (made.rgb == fill && check(slot, made.pct).is_ok()).then_some(made)
}

/// The field of the strips that a fill stands for: by how we made it, or else by how it looks.
fn field_of(made: Option<Tint>, rgb: u32, theme: &DeckTheme, row: &[DeckColor]) -> Option<Tint> {
    let by_words = made.and_then(|tint| {
        let full = theme.color(tint.slot)?;
        Some(Tint { slot: row.iter().find(|color| color.rgb == full)?.slot, ..tint })
    });
    let by_look = || (0..STEPS.len()).find_map(|i| Some(Tint { slot: row.iter().find(|color| color.steps[i] == rgb)?.slot, pct: STEPS[i] }));
    by_words.or_else(by_look)
}

fn together(fills: &[Fill]) -> Option<Picked> {
    let first = fills.first()?;
    let all = |is_same: fn(&Fill, &Fill) -> bool| fills.iter().all(|fill| is_same(fill, first));
    match first.tint {
        Some(Tint { slot, pct }) if all(|a, b| a.tint == b.tint) => Some(Picked::One { slot, pct: Some(pct) }),
        Some(Tint { slot, .. }) if all(|a, b| a.tint.map(|t| t.slot) == b.tint.map(|t| t.slot)) => Some(Picked::One { slot, pct: None }),
        None if all(|a, b| (a.tint, a.rgb) == (b.tint, b.rgb)) => None,
        _ => Some(Picked::Several("different")),
    }
}

/// The new color for words on this fill, when they cannot be read on it.
fn readable_text(text: u32, fill: u32) -> Option<u32> {
    (contrast_ratio(text, fill) < 4.5).then(|| text_on(fill))
}

/// Which parts of a group a color is for, each with its number, its place and whether it has a fill: the marked ones, or all
/// that have a fill. A marked word stands for what it lies on.
fn to_paint(parts: &[(u32, RectPt, bool)], marked: &[u32]) -> Vec<usize> {
    let filled = || (0..parts.len()).filter(|&i| parts[i].2);
    let area = |i: usize| parts[i].1.width * parts[i].1.height;
    let under = |i: usize| {
        let at = parts[i].1;
        let (x, y) = (at.left + at.width / 2.0, at.top + at.height / 2.0);
        let holds = |at: RectPt| (at.left..=at.left + at.width).contains(&x) && (at.top..=at.top + at.height).contains(&y);
        filled().filter(|&j| holds(parts[j].1)).min_by(|&a, &b| area(a).total_cmp(&area(b)))
    };
    let mut chosen: Vec<usize> =
        (0..parts.len()).filter(|&i| marked.contains(&parts[i].0)).map(|i| if parts[i].2 { i } else { under(i).unwrap_or(i) }).collect();
    if chosen.is_empty() {
        chosen = filled().collect();
    }
    if chosen.is_empty() {
        chosen = (0..parts.len()).collect();
    }
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

pub(crate) fn check(slot: Option<u8>, pct: u8) -> Result<(), HostError> {
    if STEPS.contains(&pct) && slot.is_none_or(|slot| SLOTS.contains(&slot)) {
        return Ok(());
    }
    Err(HostError::InvalidArgument("The tints of a color are 100, 80, 60, 40 and 20 %.".into()))
}

impl ColorContext {
    fn new(theme: &DeckTheme, fills: &[Fill], looks_like: Option<&str>) -> Self {
        let is_faint = fills.iter().any(|fill| fill.tint.is_some() && is_hard_to_see(fill.rgb, theme.ground));
        Self {
            deck_colors: deck_colors(&theme.colors, theme.ground),
            ground_rgb: Some(theme.ground),
            tint: together(fills),
            note: looks_like.map(|name| format!("Looks like “{name}”")).or_else(|| is_faint.then(|| "Hard to see".into())),
        }
    }
}

impl MacPowerPointHost {
    pub(crate) fn deck_theme(&self, slide: &ComDispatch) -> Result<DeckTheme, HostError> {
        let scheme = slide.get_dispatch("Design")?.get_dispatch("SlideMaster")?.get_dispatch("Theme")?.get_dispatch("ThemeColorScheme")?;
        let color = |i: u8| -> Result<u32, HostError> {
            let color = dispatch(scheme.call_get_with_args("Colors", &[ComVariant::from_i32(i.into(), self.app.ops())])?, "Colors")?;
            Ok(ole_color_to_rgb(color.get_u32("RGB")?))
        };
        let (dark, light) = (color(1)?, color(2)?);
        // Many dark templates write with Light 1 on Dark 1. Their Text 1 and Text 2 are the light ones.
        // lean: not known on a photo; read the color map of the master if a deck needs it.
        let is_swapped = self.background_rgb(slide) == Some(dark) && dark != light && {
            let fore = slide.get_dispatch("Background")?.get_dispatch("Fill")?.get_dispatch("ForeColor")?;
            fore.get_i32("ObjectThemeColor").is_ok_and(|slot| slot == BACKGROUND_1)
        };
        let place = |slot: u8| match slot {
            13 => 1 + u8::from(is_swapped),
            15 => 3 + u8::from(is_swapped),
            accent => accent,
        };
        let colors = SLOTS.into_iter().map(|slot| Ok((slot, color(place(slot))?))).collect::<Result<_, HostError>>()?;
        Ok(DeckTheme { colors, ground: self.slide_rgb(slide).unwrap_or(light) })
    }

    /// Background 1 of the deck: whichever of Light 1 and Dark 1 Text 1 is not.
    pub(crate) fn background_1(&self, slide: &ComDispatch, text_1: u32) -> Result<u32, HostError> {
        let scheme = slide.get_dispatch("Design")?.get_dispatch("SlideMaster")?.get_dispatch("Theme")?.get_dispatch("ThemeColorScheme")?;
        let color = |i: i32| -> Result<u32, HostError> {
            let color = dispatch(scheme.call_get_with_args("Colors", &[ComVariant::from_i32(i, self.app.ops())])?, "Colors")?;
            Ok(ole_color_to_rgb(color.get_u32("RGB")?))
        };
        let light = color(2)?;
        if light == text_1 { color(1) } else { Ok(light) }
    }

    pub(crate) fn set_tint(&self, slide: &ComDispatch, shape_ids: &[u32], slot: Option<u8>, pct: u8) -> Result<Vec<ShapeHandle>, HostError> {
        check(slot, pct)?;
        let theme = self.deck_theme(slide)?;
        let mut touched = Vec::new();
        for &shape_id in shape_ids {
            let shape = self.find_shape_by_id(slide, shape_id)?;
            // lean: a symbol gets a fixed color, and none from a step alone; tag it like a box when somebody misses that.
            let is_symbol = match slot.and_then(|slot| theme.mix(Base::Slot(slot), pct)) {
                Some(rgb) => self.recolor_indicator(&shape, rgb)?,
                None => self.indicator_state(&shape).is_some(),
            };
            let parts = if is_symbol { Vec::new() } else { self.parts_to_paint(&shape)? };
            for part in parts {
                if let Some(base) = slot.map(Base::Slot).or_else(|| self.base_of(&part, &theme)) {
                    self.paint_tint(&part, base, pct, &theme)?;
                }
            }
            touched.push(ShapeHandle { shape_id, name: shape.get_string("Name").unwrap_or_default() });
        }
        Ok(touched)
    }

    /// The shape itself, or parts of a group: PowerPoint empties all of them when the group gets a fill.
    pub(crate) fn parts_to_paint(&self, shape: &ComDispatch) -> Result<Vec<ComDispatch>, HostError> {
        if shape.get_i32("Type") != Ok(MSO_GROUP) {
            return Ok(vec![shape.clone()]);
        }
        let marked = || -> Result<Vec<u32>, HostError> {
            let selection = self.active_window()?.get_dispatch("Selection")?;
            if selection.get_i32("HasChildShapeRange")? == 0 {
                return Ok(Vec::new());
            }
            self.items(&selection.get_dispatch("ChildShapeRange")?)?.iter().map(|part| part.get_u32("Id")).collect()
        };
        let items = self.items(&shape.get_dispatch("GroupItems")?)?;
        let side = |item: &ComDispatch, name: &str| item.get_f64(name).unwrap_or(0.0);
        let look = |item: &ComDispatch| {
            let at = RectPt { left: side(item, "Left"), top: side(item, "Top"), width: side(item, "Width"), height: side(item, "Height") };
            Ok((item.get_u32("Id")?, at, item.get_dispatch("Fill")?.get_i32("Visible")? != 0))
        };
        let parts = items.iter().map(look).collect::<Result<Vec<_>, HostError>>()?;
        Ok(to_paint(&parts, &marked().unwrap_or_default()).into_iter().map(|i| items[i].clone()).collect())
    }

    /// `None` for a shape without a fill, or with a gradient, a pattern or a picture.
    fn plain_fill(&self, shape: &ComDispatch) -> Option<u32> {
        let fill = shape.get_dispatch("Fill").ok()?;
        let is_plain = fill.get_i32("Visible").ok()? != 0 && fill.get_i32("Type").ok()? == MSO_FILL_SOLID;
        is_plain.then(|| Some(ole_color_to_rgb(fill.get_dispatch("ForeColor").ok()?.get_u32("RGB").ok()?)))?
    }

    fn made(&self, shape: &ComDispatch) -> Option<Made> {
        made_of(&self.tag_on(shape, TAG_TINT)?, self.plain_fill(shape)?)
    }

    /// Whether the fill is a tint of ours: a mix with a color of the deck, or with one that was there.
    pub(crate) fn is_tinted(&self, shape: &ComDispatch) -> bool {
        self.made(shape).is_some()
    }

    fn base_of(&self, shape: &ComDispatch, theme: &DeckTheme) -> Option<Base> {
        let rgb = self.plain_fill(shape)?;
        if let Some(made) = self.made(shape) {
            return Some(made.base);
        }
        let slot = shape.get_dispatch("Fill").ok()?.get_dispatch("ForeColor").ok()?.get_i32("ObjectThemeColor").ok();
        // One of PowerPoint's own lighter ones has the number too, but not the color.
        let slot = slot.and_then(|slot| u8::try_from(slot).ok()).filter(|slot| theme.color(*slot) == Some(rgb));
        Some(slot.map_or(Base::Rgb(rgb), Base::Slot))
    }

    fn paint_tint(&self, shape: &ComDispatch, base: Base, pct: u8, theme: &DeckTheme) -> Result<(), HostError> {
        let ops = self.app.ops();
        let rgb = theme.mix(base, pct).ok_or_else(|| HostError::Internal(format!("no color {base:?}")))?;
        let fill = shape.get_dispatch("Fill")?;
        if self.plain_fill(shape).is_none() {
            let _ = fill.call_method("Solid", &[]);
        }
        let fore = fill.get_dispatch("ForeColor")?;
        // Also before a color of the deck: it takes away a lighter shade of PowerPoint's own.
        fore.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), ops))?;
        if pct < 100 {
            let made = serde_json::to_string(&Made { base, pct, rgb }).map_err(|e| HostError::Internal(e.to_string()))?;
            self.set_tag(shape, TAG_TINT, &made)?;
        } else {
            self.forget_tint(shape)?;
            if let Base::Slot(slot) = base {
                fore.put_prop("ObjectThemeColor", ComVariant::from_i32(slot.into(), ops))?;
            }
        }
        self.keep_readable(shape, rgb)
    }

    /// Also in a box that is still empty, or what is typed next could not be read.
    fn keep_readable(&self, shape: &ComDispatch, fill: u32) -> Result<(), HostError> {
        if shape.get_i32("HasTextFrame").unwrap_or(0) == 0 {
            return Ok(());
        }
        let frame = shape.get_dispatch("TextFrame")?;
        let text = frame.get_dispatch("TextRange")?;
        let words = if frame.get_i32("HasText").unwrap_or(0) == 0 { vec![text] } else { self.runs(&text)? };
        for run in words {
            let color = run.get_dispatch("Font")?.get_dispatch("Color")?;
            if let Some(rgb) = readable_text(ole_color_to_rgb(color.get_u32("RGB")?), fill) {
                color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), self.app.ops()))?;
            }
        }
        Ok(())
    }

    /// A plain color ends a tint.
    pub(crate) fn forget_tint(&self, shape: &ComDispatch) -> Result<(), HostError> {
        if self.tag_on(shape, TAG_TINT).is_some() {
            shape.get_dispatch("Tags")?.call_method("Delete", &[ComVariant::from_str(TAG_TINT, self.app.ops())])?;
        }
        Ok(())
    }

    /// After the theme changed.
    pub(crate) fn remix_tints(&self) -> Result<(), HostError> {
        for (_, slide) in self.slides()? {
            let shapes = self.items(&slide.get_dispatch("Shapes")?)?;
            let grouped: Vec<ComDispatch> = shapes.iter().filter_map(|s| self.items(&s.get_dispatch("GroupItems").ok()?).ok()).flatten().collect();
            let ours: Vec<_> = shapes.into_iter().chain(grouped).filter_map(|s| self.made(&s).map(|made| (s, made))).collect();
            if ours.is_empty() {
                continue;
            }
            let theme = self.deck_theme(&slide)?;
            for (shape, made) in ours {
                self.paint_tint(&shape, made.base, made.pct, &theme)?;
            }
        }
        Ok(())
    }

    /// The colors to choose from and what the selection has of them. PowerPoint is asked after a click or an edit, not each time the timer looks.
    // lean: a new theme or ground from PowerPoint's own tabs shows at the next click, unless a fill on the slide changed with it.
    pub(crate) fn colors_of(&self, snap: &SelectionSnapshot, chart: Option<&ChartContextPayload>) -> ColorContext {
        if snap.selected_shape_ids.is_empty() {
            return ColorContext::default();
        }
        let now: Seen = (snap.active_slide_id, snap.selected_shape_ids.clone(), snap.shapes.iter().map(|s| s.fill_rgb).collect(), self.edits.get());
        if let Some(known) = SEEN.with_borrow(|last| last.as_ref().filter(|(seen, _)| *seen == now).map(|(_, colors)| colors.clone())) {
            return known;
        }
        let colors = self.read_colors(snap, chart).unwrap_or_default();
        SEEN.set(Some((now, colors.clone())));
        colors
    }

    fn read_colors(&self, snap: &SelectionSnapshot, chart: Option<&ChartContextPayload>) -> Result<ColorContext, HostError> {
        let slide = self.active_slide()?;
        let theme = self.deck_theme(&slide)?;
        if let Some(chart) = chart {
            return Ok(chart_colors(theme.colors, chart));
        }
        let row = deck_colors(&theme.colors, theme.ground);
        let ids = object_ids(snap);
        let symbols = symbols_of(&snap.shapes, &ids);
        let mut fills = Vec::new();
        for seen in snap.shapes.iter().filter(|s| ids.contains(&s.shape_id)) {
            let (rgb, made) = match (symbols.iter().find(|(symbol, _)| *symbol == seen.shape_id), seen.fill_rgb) {
                (Some((id, state)), _) => (self.indicator_rgb(&self.find_shape_by_id(&slide, *id)?, state)?, None),
                (_, Some(rgb)) => (rgb, tag(seen, TAG_TINT).and_then(|tag| made_of(tag, rgb))),
                _ => continue,
            };
            let made = made.and_then(|made| if let Base::Slot(slot) = made.base { Some(Tint { slot, pct: made.pct }) } else { None });
            fills.push(Fill { rgb, tint: field_of(made, rgb, &theme, &row) });
        }
        Ok(ColorContext::new(&theme, &fills, None))
    }
}

/// A chart has its own ground, and knows how its colors were made.
pub(crate) fn chart_colors(mut colors: Vec<(u8, u32)>, chart: &ChartContextPayload) -> ColorContext {
    // The last dot, unless the deck has the same color.
    colors.extend(chart.own_rgb.map(|rgb| (OWN, rgb)));
    let theme = DeckTheme { colors, ground: chart.ground_rgb };
    let row = deck_colors(&theme.colors, theme.ground);
    let part = chart.part_rgb.map(|rgb| Fill { rgb, tint: field_of(chart.tint, rgb, &theme, &row) });
    ColorContext::new(&theme, part.as_slice(), chart.looks_like.as_deref())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::arrange::tests::shape;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use cc_charts::style::Look;
    use cc_office_com::{OfficeHost, SelectionKind, ShapeOp};

    type Numbers = &'static [(&'static str, i32)];
    type Texts = &'static [(&'static str, &'static str)];
    type Calls = Vec<(String, Vec<f64>)>;
    /// Every color in it is white, and there is one box, with words.
    const LIGHT: Numbers = &[
        ("Count", 1), ("Id", 5), ("SlideID", 7), ("ViewType", 9), ("Visible", -1), ("Type", 1), ("RGB", 0xFFFFFF), ("ObjectThemeColor", 7), ("HasTextFrame", -1), ("HasText", -1), ("HasTable", 0),
        ("Connector", 0), ("FirstSlideNumber", 1),
    ];
    const DARK: Numbers = &[
        ("Count", 1), ("Id", 5), ("SlideID", 7), ("ViewType", 9), ("Visible", -1), ("Type", 1), ("RGB", 0), ("ObjectThemeColor", 7), ("HasTextFrame", -1), ("HasText", -1), ("HasTable", 0),
        ("Connector", 0), ("Height", 20),
    ];
    /// The same without words, and with a fixed color.
    const FIXED: Numbers = &[
        ("Count", 1), ("Id", 5), ("SlideID", 7), ("ViewType", 9), ("Visible", -1), ("Type", 1), ("RGB", 0xFFFFFF), ("ObjectThemeColor", 0), ("HasTextFrame", 0), ("HasTable", 0), ("Connector", 0),
        ("FirstSlideNumber", 1),
    ];
    const NO_FILL: Numbers = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("ViewType", 9), ("Visible", 0), ("Type", 1), ("RGB", 0xFFFFFF), ("HasTextFrame", 0), ("HasTable", 0), ("Connector", 0), ("FirstSlideNumber", 1)];
    const PLAN: Texts = &[("FullName", "/Plan.pptx"), ("Name", "Box")];
    /// White is 60 % of this blue, says the tag: in the fake one every color is the same, and this shows what is mixed from what.
    const TINTED: Texts = &[("FullName", "/Plan.pptx"), ("Name", "Box"), (TAG_TINT, r#"{"base":{"rgb":1193046},"pct":60,"rgb":16777215}"#)];
    const BLUE: u32 = 0x123456;
    const BALL: Texts = &[("FullName", "/Plan.pptx"), ("Name", "CC_INDICATOR"), ("Value", r#"{"kind":"checkbox","state":"empty"}"#)];

    fn batch(numbers: Numbers, texts: Texts, op: ShapeOp) -> (Calls, Result<(), HostError>) {
        with_fake(None, numbers, |app| {
            fake_says(numbers, texts);
            fake_host(app).apply_shape_batch(&[op]).map(|_| ())
        })
    }

    fn puts(calls: &Calls, name: &str) -> Vec<f64> {
        calls.iter().filter(|call| call.0.strip_suffix('=') == Some(name)).map(|call| call.1[0]).collect()
    }

    fn tint_op(slot: Option<u8>, pct: u8) -> ShapeOp {
        ShapeOp::SetTint { shape_ids: vec![5], slot, pct }
    }

    fn ole(rgb: u32) -> f64 {
        f64::from(rgb_to_ole_color(rgb))
    }

    #[test]
    fn each_step_is_one_undo_step() {
        for (numbers, ground, words) in [(LIGHT, 0xFFFFFF, 0x0F172A), (DARK, 0, 0xFFFFFF)] {
            for pct in STEPS {
                let (calls, done) = batch(numbers, PLAN, tint_op(Some(7), pct));
                assert_eq!((done, times(&calls, "Run")), (Ok(()), 1), "{pct}");
                // The words had the color of the fill, so they get another one, in the same step.
                assert_eq!(puts(&calls, "RGB"), [ole(ground), ole(words)]);
                // Only the full color is PowerPoint's own, which changes with every theme. A tint is told by its tag.
                let is_full = pct == 100;
                assert_eq!((puts(&calls, "ObjectThemeColor"), times(&calls, "Add")), if is_full { (vec![7.0], 0) } else { (vec![], 1) }, "{pct}");
                assert_eq!(times(&calls, "Solid"), 0, "it is solid already");
            }
        }
    }

    #[test]
    fn a_step_alone_keeps_the_color_of_each_shape() {
        let (calls, done) = batch(FIXED, TINTED, tint_op(None, 20));
        assert_eq!((done, puts(&calls, "RGB"), times(&calls, "Add"), times(&calls, "Run")), (Ok(()), vec![ole(tinted(BLUE, 20, 0xFFFFFF))], 1, 1), "20 % of the blue, not of its tint");
        let (calls, _) = batch(FIXED, TINTED, tint_op(None, 100));
        assert_eq!((puts(&calls, "RGB"), times(&calls, "Delete"), times(&calls, "Add")), (vec![ole(BLUE)], 1, 0), "the very first color again");
        assert!(puts(&calls, "ObjectThemeColor").is_empty(), "which was none of the deck");
        let own = |numbers| puts(&batch(numbers, PLAN, tint_op(None, 100)).0, "ObjectThemeColor");
        assert_eq!((own(LIGHT), own(FIXED)), (vec![7.0], vec![]), "a color of the deck stays one, a fixed one too");
        let (calls, done) = batch(NO_FILL, PLAN, tint_op(None, 40));
        assert_eq!((done, puts(&calls, "RGB").len(), times(&calls, "Solid"), times(&calls, "Add")), (Ok(()), 0, 0, 0), "a shape without a fill gets none");
        let (calls, _) = batch(NO_FILL, PLAN, tint_op(Some(5), 40));
        assert_eq!((puts(&calls, "RGB").len(), times(&calls, "Solid")), (1, 1));
    }

    #[test]
    fn a_tag_counts_only_while_the_fill_is_what_we_gave() {
        let made = Made { base: Base::Slot(6), pct: 60, rgb: 0x6EC4B9 };
        let json = serde_json::to_string(&made).unwrap();
        assert_eq!(json, r#"{"base":{"slot":6},"pct":60,"rgb":7259321}"#);
        assert_eq!(made_of(&json, 0x6EC4B9), Some(made));
        assert_eq!(made_of(&json, 0x6EC4BA), None, "somebody painted it since");
        for foreign in ["60", "", "{}", r#"{"base":{"slot":6},"pct":55,"rgb":1}"#, r#"{"base":{"slot":2},"pct":60,"rgb":1}"#, r#"{"base":{"slot":300},"pct":60,"rgb":1}"#, r#"{"base":"slot","pct":60,"rgb":1}"#] {
            assert_eq!(made_of(foreign, 1), None, "{foreign}");
        }
    }

    #[test]
    fn a_new_theme_mixes_our_tints_anew_and_no_others() {
        let night = deck_in(Look::SLATE);
        let teal = night.color(6).unwrap();
        assert_eq!(night.mix(Base::Slot(6), 60), Some(tinted(teal, 60, night.ground)));
        assert_eq!(night.mix(Base::Rgb(BLUE), 60), Some(tinted(BLUE, 60, night.ground)), "a color of the user's own stays the base");

        const REPAINTED: Texts = &[("FullName", "/Plan.pptx"), ("Name", "Box"), (TAG_TINT, r#"{"base":{"rgb":1193046},"pct":60,"rgb":1193046}"#)];
        const FOREIGN: Texts = &[("FullName", "/Plan.pptx"), ("Name", "Box"), (TAG_TINT, "60")];
        let remixed = |numbers: Numbers, texts: Texts| {
            let (calls, done) = with_fake(None, numbers, |app| {
                fake_says(numbers, texts);
                fake_host(app).set_look(Look::SLATE, true)
            });
            assert_eq!((done, times(&calls, "Run")), (Ok(()), 1));
            puts(&calls, "RGB")
        };
        let fill = ole(tinted(BLUE, 60, 0xFFFFFF));
        assert_eq!(remixed(FIXED, TINTED), [fill; 2], "the shape, and the one in its group");
        let [first, words, ..] = remixed(LIGHT, TINTED)[..] else { panic!("the words are not looked at") };
        assert_eq!((first, words), (fill, ole(text_on(tinted(BLUE, 60, 0xFFFFFF)))));
        for texts in [REPAINTED, FOREIGN, PLAN] {
            assert!(remixed(FIXED, texts).is_empty(), "{texts:?}");
        }
        assert!(remixed(NO_FILL, TINTED).is_empty(), "the fill was taken away since");
    }

    #[test]
    fn no_other_tint_can_be_made() {
        for (slot, pct) in [(Some(7), 50), (Some(7), 0), (None, 90), (Some(1), 60), (Some(14), 60), (Some(0), 100)] {
            let (calls, done) = batch(LIGHT, PLAN, tint_op(slot, pct));
            assert!(matches!(done, Err(HostError::InvalidArgument(_))), "{slot:?} {pct}");
            assert!(calls.iter().all(|call| !call.0.ends_with('=')), "{calls:?}");
        }
        let op: ShapeOp = serde_json::from_str(r#"{"op":"set_tint","shape_ids":[5],"slot":7,"pct":60}"#).unwrap();
        assert_eq!(op, tint_op(Some(7), 60));
        assert_eq!(serde_json::from_str::<ShapeOp>(r#"{"op":"set_tint","shape_ids":[5],"pct":60}"#).unwrap(), tint_op(None, 60));
    }

    #[test]
    fn a_group_is_painted_part_by_part() {
        // PowerPoint empties all parts of a group that gets a fill as a whole.
        const GROUP: Numbers = &[
            ("Count", 2), ("Id", 5), ("SlideID", 7), ("ViewType", 9), ("Visible", -1), ("Type", MSO_GROUP), ("RGB", 0xFFFFFF), ("ObjectThemeColor", 7), ("HasTextFrame", 0), ("HasTable", 0), ("Connector", 0),
            ("HasChildShapeRange", 0), ("FirstSlideNumber", 1),
        ];
        for op in [tint_op(Some(7), 100), ShapeOp::SetFillRgb { shape_ids: vec![5], rgb: BLUE }] {
            let (calls, done) = batch(GROUP, PLAN, op.clone());
            assert_eq!((done, puts(&calls, "RGB").len(), times(&calls, "Solid"), times(&calls, "Run")), (Ok(()), 2, 2, 1), "{op:?}");
        }
    }

    #[test]
    fn a_color_goes_to_the_marked_part_or_to_all_that_have_one() {
        let part = |id, left: f64, top: f64, size: f64, has_fill| (id, RectPt { left, top, width: size, height: size }, has_fill);
        // A ring around two balls, a ball with its word on it, and words beside it all.
        let parts = [part(1, 0.0, 0.0, 100.0, true), part(2, 10.0, 10.0, 30.0, true), part(3, 60.0, 60.0, 30.0, true), part(4, 65.0, 65.0, 20.0, false), part(5, 200.0, 0.0, 20.0, false)];
        assert_eq!(to_paint(&parts, &[]), [0, 1, 2], "the words get no box");
        assert_eq!(to_paint(&parts, &[2]), [1]);
        assert_eq!(to_paint(&parts, &[4]), [2], "the ball under the word, not the ring around it");
        assert_eq!(to_paint(&parts, &[3, 4]), [2], "once");
        assert_eq!(to_paint(&parts, &[5]), [4], "nothing lies under it");
        assert_eq!(to_paint(&parts[3..], &[]), [0, 1], "none has a fill yet");
    }

    #[test]
    fn a_plain_color_ends_a_tint() {
        let plain = || ShapeOp::SetFillRgb { shape_ids: vec![5], rgb: 0x123456 };
        let (calls, done) = batch(LIGHT, TINTED, plain());
        assert_eq!((done, times(&calls, "Delete"), times(&calls, "Run")), (Ok(()), 1, 1));
        assert_eq!(puts(&calls, "RGB"), [f64::from(rgb_to_ole_color(0x123456))], "and leaves the words alone, as before");
        assert_eq!(times(&batch(LIGHT, PLAN, plain()).0, "Delete"), 0);
    }

    #[test]
    fn a_symbol_is_painted_and_not_filled() {
        let (calls, done) = batch(DARK, BALL, tint_op(Some(7), 60));
        assert_eq!((done, times(&calls, "Solid"), puts(&calls, "ObjectThemeColor").len()), (Ok(()), 0, 0), "a fill would hide how full it is");
        assert!(!puts(&calls, "RGB").is_empty());
        let (calls, done) = batch(DARK, BALL, tint_op(None, 60));
        assert_eq!((done, puts(&calls, "RGB").len()), (Ok(()), 0));
    }

    #[test]
    fn words_change_only_when_they_cannot_be_read() {
        assert_eq!(readable_text(0xFFFFFF, 0x12263F), None);
        assert_eq!(readable_text(0x7A1F2B, 0xF3DDE0), None, "a color of the user's own that can be read stays");
        assert_eq!(readable_text(0xFFFFFF, 0xDAE3F3), Some(0x0F172A));
        assert_eq!(readable_text(0x0F172A, 0x12263F), Some(0xFFFFFF));
        assert_eq!(readable_text(0xFFFFFF, 0x7C7C7C), Some(0), "neither white nor slate is enough on it");
    }

    /// A deck that our Theme button gave this look.
    pub(crate) fn deck_in(look: Look) -> DeckTheme {
        let there = crate::looks::theme_colors(look.style());
        let place = |slot: u8| match slot {
            13 => 1,
            15 => 3,
            accent => accent,
        };
        DeckTheme { colors: SLOTS.map(|slot| (slot, there[usize::from(place(slot)) - 1])).to_vec(), ground: there[1] }
    }

    /// Boxes in such a deck, each with its fill, and what the row of colors shows when they are all selected.
    pub(crate) fn boxes(look: Look, tints: &[Tint]) -> (Vec<u32>, ColorContext) {
        let theme = deck_in(look);
        let row = deck_colors(&theme.colors, theme.ground);
        let fills = tints.iter().map(|tint| {
            let rgb = theme.mix(Base::Slot(tint.slot), tint.pct).unwrap();
            Fill { rgb, tint: field_of(Some(*tint), rgb, &theme, &row) }
        });
        let fills: Vec<Fill> = fills.collect();
        (fills.iter().map(|fill| fill.rgb).collect(), ColorContext::new(&theme, &fills, None))
    }

    fn theme() -> DeckTheme {
        // As in many templates: two equal ones, and white as accent 3.
        let rgb = [0x12263F, 0x0E9C8A, 0xFFFFFF, 0x0E9C8A, 0xD97706, 0x7F8FA6, 0x1A1A1A, 0x12263F];
        DeckTheme { colors: SLOTS.into_iter().zip(rgb).collect(), ground: 0xFFFFFF }
    }

    fn fill(rgb: u32, made: Option<Tint>) -> Fill {
        let theme = theme();
        Fill { rgb, tint: field_of(made, rgb, &theme, &deck_colors(&theme.colors, theme.ground)) }
    }

    #[test]
    fn the_ring_is_on_what_the_selection_has() {
        let made = |slot: u8, pct: u8| Some(Tint { slot, pct });
        let teal = |pct: u8| fill(tinted(0x0E9C8A, pct, 0xFFFFFF), made(6, pct));
        assert_eq!(teal(60).tint, made(6, 60));
        assert_eq!(fill(0x6EC4B9, made(8, 60)).tint, made(6, 60), "accent 4 is the same color, and the row has it once");
        assert_eq!(fill(0x445566, made(6, 60)).tint, made(6, 60), "mixed before PowerPoint got other colors");
        assert_eq!(fill(0x6EC4B9, None).tint, made(6, 60), "a fixed color that looks the same");
        assert_eq!(fill(0x12263F, None).tint, made(5, 100));
        assert_eq!(fill(0x0B7567, None).tint, None, "one of PowerPoint's own darker ones");
        assert_eq!(fill(0x123456, None).tint, None);

        let of = |fills: &[Fill]| ColorContext::new(&theme(), fills, None).tint;
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[teal(60), teal(60)]), Some(Picked::One { slot: 6, pct: Some(60) }));
        assert_eq!(of(&[teal(60), teal(20)]), Some(Picked::One { slot: 6, pct: None }));
        assert_eq!(of(&[teal(60), fill(0x12263F, None)]), Some(Picked::Several("different")));
        assert_eq!(of(&[teal(60), fill(0x123456, None)]), Some(Picked::Several("different")));
        assert_eq!(of(&[fill(0x123456, None), fill(0x654321, None)]), Some(Picked::Several("different")));
        assert_eq!(of(&[fill(0x123456, None), fill(0x123456, None)]), None, "one color that is none of the deck");
        let json = |fills: &[Fill]| serde_json::to_value(ColorContext::new(&theme(), fills, None)).unwrap();
        assert_eq!(json(&[teal(60)])["tint"], serde_json::json!({ "slot": 6, "pct": 60 }));
        assert_eq!(json(&[teal(60), teal(20)])["tint"], serde_json::json!({ "slot": 6, "pct": null }));
        assert_eq!(json(&[teal(60), fill(0x12263F, None)])["tint"], "different");
        let white = json(&[fill(0xFFFFFF, None)]);
        assert_eq!((&white["note"], &white["ground_rgb"]), (&"Hard to see".into(), &0xFFFFFF.into()));
        assert_eq!(json(&[teal(60)])["note"], serde_json::Value::Null);
        assert_eq!(json(&[fill(0xF9F9F9, None)])["note"], serde_json::Value::Null, "nobody asked for a tint of that white card");
    }

    #[test]
    fn the_timer_asks_nothing_while_nothing_changes() {
        let mut one = SelectionSnapshot { active_slide_id: 7, active_slide_index: 1, zoom_percent: 100.0, selection_kind: SelectionKind::Shapes, selected_shape_ids: vec![5], shapes: vec![shape(5, &[])] };
        one.shapes[0].fill_rgb = Some(0xFFFFFF);
        let mut other = one.clone();
        other.shapes[0].fill_rgb = Some(0x123456);
        let none = SelectionSnapshot { selected_shape_ids: Vec::new(), ..one.clone() };
        // How many questions these looks of the timer cost, and what the last one says. `None` is an edit of ours.
        let looks = |looks: &[Option<&SelectionSnapshot>]| {
            SEEN.take();
            let (calls, last) = with_fake(None, LIGHT, |app| {
                fake_says(LIGHT, PLAN);
                let host = fake_host(app);
                looks.iter().fold(ColorContext::default(), |last, look| match look {
                    Some(snap) => host.colors_of(snap, None),
                    None => {
                        host.count_edit();
                        last
                    }
                })
            });
            (calls.len(), last)
        };
        let (click, context) = looks(&[Some(&one)]);
        println!("{click} questions after a click");
        assert!((1..60).contains(&click), "{click}");
        assert_eq!((context.deck_colors.len(), context.tint), (1, Some(Picked::One { slot: 5, pct: Some(100) })));
        assert_eq!(looks(&[Some(&one); 50]), (click, context.clone()));
        assert_eq!(looks(&[Some(&one), None, Some(&one)]).0, 2 * click, "an edit of ours");
        assert_eq!(looks(&[Some(&one), Some(&other)]).0, 2 * click, "one of the user, or an undo");
        assert_eq!(looks(&[Some(&none)]), (0, ColorContext::default()));

        // The tag came with the selection, and costs nothing more.
        let mut tinted = one.clone();
        tinted.shapes[0].tags = vec![(TAG_TINT.into(), r#"{"base":{"slot":5},"pct":40,"rgb":16777215}"#.into())];
        let (cost, context) = looks(&[Some(&tinted)]);
        assert_eq!((cost, context.tint), (click, Some(Picked::One { slot: 5, pct: Some(40) })));
        tinted.shapes[0].fill_rgb = Some(0x123456);
        assert_eq!(looks(&[Some(&tinted)]).1.tint, None, "painted since");
    }
}
