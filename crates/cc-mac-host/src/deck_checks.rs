//! Reads the open deck into what the quality and review rules take. It only reads: no edit, no Undo step.

use std::cell::RefCell;
use std::collections::HashMap;

use cc_charts::style::Look;
use cc_core::mlr::citations::Anchor;
use cc_core::mlr::compliance::Theme;
use cc_core::mlr::lint::{check_deck, check_slide, edits, Change, Chart, Finding, Role, Run, Settings, Shape, Slide, SlideCheck, Table, OURS};
use cc_office_com::HostError;
use cc_ooxml::TAG_ELEMENT_ID;

use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::deck::TAG_FIELD;
use crate::elements::dispatch;
use crate::figures::TAG_FIGURE;
use crate::host::MacPowerPointHost;
use crate::references_slide::TAG_REFSLIDE;
use crate::hint;
use crate::layout::MSO_GROUP;
use crate::parts::{Part, PartTag, MARGIN, TAG_PART};
use crate::review::{Refs, TAG_LIST, UNFILLED_SOURCE};

/// Kinds of placeholder: the titles, what is only furniture (page number, footer, date), and the text of the notes.
const TITLES: [i32; 3] = [1, 3, 5];
const FURNITURE: [i32; 3] = [13, 15, 16];
const NOTES_TEXT: i32 = 2;
const SOURCE_WORDS: [&str; 4] = ["source:", "sources:", "reference:", "references:"];

/// review.rs writes this on a shape with a citation: what it cites, and the raised number it put there.
const TAG_CITE: &str = "CC_CITE";
/// elements.rs writes this on a Harvey ball, a checkbox and the like.
const TAG_INDICATOR: &str = "CC_INDICATOR";
/// deck.rs writes these on its title, agenda and section slides.
const TAG_SECTION: &str = "CC_SECTION";
const TAG_CHAPTER: &str = "CC_CHAPTER";
/// How the layouts of such slides begin, PowerPoint's and ours.
// lean: known by their English names only.
const DIVIDER_LAYOUTS: [&str; 4] = ["Title Slide", "Section Header", "Section Slide", "Sub-section Slide"];

/// Keys of the findings that are ignored, on their slide or, for those about the whole deck, on the deck.
const TAG_IGNORED: &str = "CC_IGNORED";

thread_local! {
    /// Per-slide check results for the active deck, keyed by `slide_id`.
    static SLIDE_CACHE: RefCell<(String, HashMap<u32, SlideCheck>)> = RefCell::new((String::new(), HashMap::new()));
}

/// Drops all cached per-slide check results.
pub(crate) fn clear_slide_cache() {
    SLIDE_CACHE.with_borrow_mut(|(deck, map)| {
        deck.clear();
        map.clear();
    });
}

/// Drops the cached check result for a single slide so the next check re-scans only that slide.
pub(crate) fn invalidate_slide(slide_id: u32) {
    SLIDE_CACHE.with_borrow_mut(|(_, map)| {
        map.remove(&slide_id);
    });
}

/// What the column lists: each finding with the id of its slide, `None` for what is about the whole deck.
pub(crate) struct Checked {
    pub(crate) found: Vec<(Option<u32>, Finding)>,
    /// How many more are ignored.
    pub(crate) ignored: usize,
    /// Slides whose shapes could not be listed.
    pub(crate) unread: usize,
    /// How many slides the deck has.
    pub(crate) slides: usize,
    pub(crate) refs: Refs,
    pub(crate) anchors: Vec<Anchor>,
}

impl MacPowerPointHost {
    pub(crate) fn check_the_deck(&self) -> Result<Checked, HostError> {
        let settings = self.check_settings()?;
        let deck_path = self.deck_path().unwrap_or_default();
        let slides = self.slides()?;
        let prev_cache = SLIDE_CACHE.with_borrow(|(cached_deck, map)| {
            if *cached_deck == deck_path { map.clone() } else { HashMap::new() }
        });
        let mut next_cache = HashMap::with_capacity(slides.len());
        let (mut checks, mut lists, mut unread) = (Vec::with_capacity(slides.len()), Vec::with_capacity(slides.len()), 0);
        for (i, (slide_id, slide)) in slides.iter().enumerate() {
            let mut check = if let Some(hit) = prev_cache.get(slide_id) {
                next_cache.insert(*slide_id, hit.clone());
                hit.clone()
            } else if self.tag_on(slide, TAG_REFSLIDE).is_some() {
                // Our own list of references is made of numbers and names that the rules would question.
                let empty = SlideCheck::default();
                next_cache.insert(*slide_id, empty.clone());
                empty
            } else {
                let read = self.slide_for_check(slide);
                unread += usize::from(read.is_err());
                match read {
                    Ok(read) => {
                        let check = check_slide(&settings, &read, i as u32);
                        next_cache.insert(*slide_id, check.clone());
                        check
                    }
                    Err(_) => SlideCheck::default(),
                }
            };
            // Re-index cached findings so added, deleted, or reordered slides report the right number.
            for finding in &mut check.findings {
                finding.slide = Some(i as u32);
            }
            checks.push(check);
            lists.push(self.ignored_on(slide));
        }
        SLIDE_CACHE.with_borrow_mut(|(cached_deck, map)| {
            *cached_deck = deck_path;
            *map = next_cache;
        });
        let of_the_deck = self.ignored_on(&self.active_presentation()?);
        let (refs, anchors) = self.references()?;
        let all = check_deck(&settings, &checks, &refs.refs, &anchors, None);
        let mut checked = Checked { found: Vec::new(), ignored: 0, unread, slides: slides.len(), refs, anchors };
        for finding in all {
            let slide = finding.slide.map(|i| i as usize);
            if slide.map_or(&of_the_deck, |i| &lists[i]).contains(&finding.key()) {
                checked.ignored += 1;
            } else {
                checked.found.push((slide.map(|i| slides[i].0), finding));
            }
        }
        Ok(checked)
    }

    /// Puts one finding right, as one step to undo. The slide is looked at again first, so that only what is still there
    /// is changed.
    pub(crate) fn fix_finding(&self, slide_id: u32, key: &str) -> Result<(), HostError> {
        if self.fix_one(slide_id, key)? {
            self.offer_undo("Fixed.");
        }
        Ok(())
    }

    /// `false` when there was a source line already, which is only selected then.
    pub(crate) fn fix_one(&self, slide_id: u32, key: &str) -> Result<bool, HostError> {
        let slide = self.find_slide_by_id(slide_id)?;
        let index = slide.get_i32("SlideIndex")?.max(1) as u32 - 1;
        let settings = self.check_settings()?;
        let now = check_slide(&settings, &self.slide_for_check(&slide)?, index);
        self.fix_one_in(&slide, slide_id, &now, key)
    }

    pub(crate) fn fix_one_in(&self, slide: &ComDispatch, slide_id: u32, now: &SlideCheck, key: &str) -> Result<bool, HostError> {
        let mut same = now.findings.iter().filter(|finding| finding.key() == key);
        let Some((shape_id, change)) = same.find_map(|finding| Some((finding.shape_id, finding.change.as_ref()?))) else {
            return Err(hint("This has changed since the check. Check again."));
        };
        if *change == Change::SourceLine {
            self.go_to_slide(slide_id)?;
            let had_one = self.parts_on(slide)?.iter().any(|(_, tag)| tag.part == Part::Source);
            self.insert_part(Part::Source)?;
            if !had_one {
                invalidate_slide(slide_id);
            }
            // Then it is only selected, and says so.
            return Ok(!had_one);
        }
        self.edit_step(|| self.apply_change(slide, shape_id, change))?;
        invalidate_slide(slide_id);
        Ok(true)
    }

    /// Not listed again, also after the file was closed. Clean Up takes this out with the other notes of a review.
    pub(crate) fn ignore_finding(&self, slide_id: Option<u32>, key: &str) -> Result<(), HostError> {
        let owner = match slide_id {
            Some(id) => self.find_slide_by_id(id)?,
            None => self.active_presentation()?,
        };
        let mut list = self.ignored_on(&owner);
        if !list.iter().any(|there| there == key) {
            list.push(key.to_string());
        }
        let json = serde_json::to_string(&list).map_err(|err| HostError::Internal(err.to_string()))?;
        self.edit_step(|| self.set_tag(&owner, TAG_IGNORED, &json))?;
        self.offer_undo("Ignored.");
        Ok(())
    }

    fn ignored_on(&self, owner: &ComDispatch) -> Vec<String> {
        self.tag_on(owner, TAG_IGNORED).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    pub(crate) fn check_settings(&self) -> Result<Settings, HostError> {
        // lean: nothing keeps allowed words or compliance texts yet.
        Ok(Settings { theme: self.theme_for_check()?, allowed: Vec::new(), compliance: None })
    }

    fn apply_change(&self, slide: &ComDispatch, shape_id: Option<u32>, change: &Change) -> Result<(), HostError> {
        let shape = self.find_shape_by_id(slide, shape_id.unwrap_or_default())?;
        let ops = self.app.ops();
        let number = |value: f64| ComVariant::from_f32(value as f32, ops);
        let paint = |color: &ComDispatch, from: u32, to: u32| {
            if own_rgb(color) != Some(from) {
                return Ok(());
            }
            color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(to), ops))
        };
        match *change {
            Change::Remove => return shape.call_method("Delete", &[]).map(drop),
            Change::Edge { top, to } => return shape.put_prop(if top { "Top" } else { "Left" }, number(to)),
            Change::Color { from, to, fill: true } => return paint(&shape.get_dispatch("Fill")?.get_dispatch("ForeColor")?, from, to),
            _ => {}
        }
        for leaf in self.leaves(&shape)? {
            if !leaf.get_i32("HasTextFrame").is_ok_and(|v| v != 0) {
                continue;
            }
            let text = leaf.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
            if let Change::Words { was, now } = change {
                let own = self.without_ours(&leaf, &text)?;
                let whole = own.map_or_else(|| text.get_string("Text"), |parts| Ok(parts.concat()))?;
                for (start, length, new) in edits(&whole, was, now) {
                    let at = [start, length].map(|v| ComVariant::from_i32(v, ops));
                    dispatch(text.call_get_with_args("Characters", &at)?, "Characters")?.put_prop("Text", ComVariant::from_str(&new, ops))?;
                }
                continue;
            }
            for run in self.runs(&text)? {
                let font = run.get_dispatch("Font")?;
                match change {
                    Change::Font { from, to } if font.get_string("Name").as_ref() == Ok(from) => font.put_prop("Name", ComVariant::from_str(to, ops))?,
                    Change::MinSize(min) if font.get_f64("Size")? < *min => font.put_prop("Size", number(*min))?,
                    Change::Color { from, to, .. } => paint(&font.get_dispatch("Color")?, *from, *to)?,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// One slide. Hidden shapes and shapes that cannot be read are left out.
    // lean: nothing marks a slide as shown outside the company yet, so `external` stays off.
    pub(crate) fn slide_for_check(&self, slide: &ComDispatch) -> Result<Slide, HostError> {
        let mut read = Slide::default();
        for shape in self.items(&slide.get_dispatch("Shapes")?)? {
            self.shape_for_check(&shape, &mut read);
        }
        read.notes = self.notes_for_check(slide).unwrap_or_default();
        read.needs_no_source = self.is_divider(slide);
        Ok(read)
    }

    /// A title, agenda or section slide.
    fn is_divider(&self, slide: &ComDispatch) -> bool {
        let layout = || slide.get_dispatch("CustomLayout").and_then(|layout| layout.get_string("Name"));
        self.tag_on(slide, TAG_SECTION).is_some()
            // On a slide where a chapter starts, this tag says which chapter.
            || matches!(self.tag_on(slide, TAG_CHAPTER).as_deref(), Some("title" | "agenda"))
            || layout().is_ok_and(|name| DIVIDER_LAYOUTS.iter().any(|start| name.starts_with(start)))
    }

    /// Adds the shape, or nothing of it when a part cannot be read.
    fn shape_for_check(&self, shape: &ComDispatch, to: &mut Slide) -> Option<()> {
        if shape.get_i32("Visible") == Ok(0) {
            return None;
        }
        let id = shape.get_u32("Id").ok()?;
        let name = shape.get_string("Name").unwrap_or_default();
        let (left, top) = (shape.get_f64("Left").ok()?, shape.get_f64("Top").ok()?);
        let [width, height] = ["Width", "Height"].map(|side| shape.get_f64(side).unwrap_or(0.0));
        let (mut runs, mut charts, mut fill_rgb) = (Vec::<Run>::new(), Vec::new(), None);
        let mut table = None;
        let is_ours = |shape: &ComDispatch| [TAG_ELEMENT_ID, TAG_FIGURE, TAG_INDICATOR].iter().any(|tag| self.tag_on(shape, tag).is_some());
        let mut drawn = is_ours(shape);
        if shape.get_i32("HasTable").is_ok_and(|v| v != 0) {
            table = Some(Table { shape_id: id, name: name.clone(), cells: self.cells_for_check(shape).ok()? });
        } else {
            // lean: the fills of shapes in a group are not looked at.
            let is_group = shape.get_i32("Type") == Ok(MSO_GROUP);
            if !is_group {
                let fill = shape.get_dispatch("Fill").ok().filter(|fill| fill.get_i32("Visible").is_ok_and(|v| v != 0));
                fill_rgb = fill.and_then(|fill| own_rgb(&fill.get_dispatch("ForeColor").ok()?)).filter(|_| !self.is_tinted(shape));
            }
            let leaves = self.leaves(shape).ok()?;
            // Somebody grouped a chart's pieces: ours when all of them are.
            drawn |= is_group && !leaves.is_empty() && leaves.iter().all(is_ours);
            for leaf in leaves {
                if leaf.get_i32("HasChart").is_ok_and(|v| v != 0) {
                    charts.push(Chart { shape_id: id, texts: self.chart_for_check(&leaf)? });
                }
                // So that the last word of one shape in a group and the first of the next stay two words.
                if let Some(last) = runs.last_mut().filter(|run| !run.text.ends_with('\n')) {
                    last.text.push('\n');
                }
                runs.extend(self.runs_for_check(&leaf)?);
            }
        }
        let role = self.role_for_check(shape, &name, &runs);
        to.shapes.push(Shape { id, name, role, left, top, width, height, fill_rgb, runs, drawn });
        to.tables.extend(table);
        to.charts.extend(charts);
        Some(())
    }

    fn runs_for_check(&self, shape: &ComDispatch) -> Option<Vec<Run>> {
        if !shape.get_i32("HasTextFrame").is_ok_and(|v| v != 0) {
            return Some(Vec::new());
        }
        let frame = shape.get_dispatch("TextFrame").ok()?;
        if frame.get_i32("HasText") == Ok(0) {
            return Some(Vec::new());
        }
        let run = |run: ComDispatch| {
            let font = run.get_dispatch("Font").ok()?;
            Some(Run {
                text: run.get_string("Text").ok()?,
                // "+mn-lt" and "+mj-lt" are the theme's own fonts.
                font: font.get_string("Name").ok().filter(|name| !name.starts_with('+')),
                size_pt: font.get_f64("Size").ok(),
                rgb: font.get_dispatch("Color").ok().and_then(|color| own_rgb(&color)),
            })
        };
        let range = frame.get_dispatch("TextRange").ok()?;
        let mut runs: Vec<Run> = self.runs(&range).ok()?.into_iter().map(run).collect::<Option<_>>()?;
        if let Some(own) = self.without_ours(shape, &range).ok()? {
            runs.iter_mut().zip(own).for_each(|(run, text)| run.text = text);
        }
        Some(runs)
    }

    /// The text in its parts of one format, with what we wrote into it ourselves made neutral: the list of references and
    /// the raised numbers. Each place stays where it was, as PowerPoint counts. `None` when nothing in it is ours.
    // lean: a list that somebody typed over, and a raised number of theirs that reads like one of ours, are not told apart.
    pub(crate) fn without_ours(&self, shape: &ComDispatch, range: &ComDispatch) -> Result<Option<Vec<String>>, HostError> {
        let list = self.tag_on(shape, TAG_LIST);
        let cites: Vec<Anchor> = self.tag_on(shape, TAG_CITE).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        let marks: Vec<&str> = cites.iter().map(|cite| cite.last_rendered.as_str()).filter(|mark| !mark.is_empty()).collect();
        if list.is_none() && marks.is_empty() {
            return Ok(None);
        }
        let runs = self.runs(range)?;
        let texts = runs.iter().map(|run| run.get_string("Text")).collect::<Result<Vec<_>, _>>()?;
        let whole = texts.concat();
        let listed = list.and_then(|list| whole.find(&list).map(|at| at..at + list.len()));
        let (mut from, mut own) = (0, Vec::new());
        for (run, text) in runs.iter().zip(texts) {
            let is_raised = !marks.is_empty() && run.get_dispatch("Font")?.get_i32("Superscript").is_ok_and(|v| v != 0);
            let raised: Vec<_> = marks.iter().filter(|_| is_raised).flat_map(|mark| text.match_indices(*mark)).map(|(at, mark)| at..at + mark.len()).collect();
            let is_ours = |at: usize| listed.as_ref().is_some_and(|list| list.contains(&(from + at))) || raised.iter().any(|mark| mark.contains(&at));
            let neutral = text.char_indices().flat_map(|(at, c)| {
                let (c, times) = if is_ours(at) { (OURS, c.len_utf16()) } else { (c, 1) };
                std::iter::repeat_n(c, times)
            });
            own.push(neutral.collect());
            from += text.len();
        }
        Ok(Some(own))
    }

    fn cells_for_check(&self, shape: &ComDispatch) -> Result<Vec<Vec<String>>, HostError> {
        let table = shape.get_dispatch("Table")?;
        let count = |name: &str| table.get_dispatch(name)?.get_i32("Count");
        let columns = count("Columns")?;
        let cell = |row: i32, column: i32| {
            let at = [row, column].map(|v| ComVariant::from_i32(v, self.app.ops()));
            let shape = dispatch(table.call_get_with_args("Cell", &at)?, "Table.Cell")?.get_dispatch("Shape")?;
            shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.get_string("Text")
        };
        (1..=count("Rows")?).map(|row| (1..=columns).map(|column| cell(row, column)).collect()).collect()
    }

    /// Title, axis titles and series names.
    // lean: not the words typed into data labels, or the names of the categories.
    fn chart_for_check(&self, shape: &ComDispatch) -> Option<Vec<String>> {
        let chart = shape.get_dispatch("Chart").ok()?;
        let title = |owner: &ComDispatch, name: &str| {
            let has_one = owner.get_i32("HasTitle").is_ok_and(|v| v != 0);
            has_one.then(|| owner.get_dispatch(name).ok()?.get_string("Text").ok()).flatten()
        };
        let mut texts: Vec<String> = title(&chart, "ChartTitle").into_iter().collect();
        // A pie has no axes.
        for kind in [1, 2] {
            let axis = chart.call_get_with_args("Axes", &[ComVariant::from_i32(kind, self.app.ops())]).ok().and_then(|v| v.into_dispatch());
            texts.extend(axis.and_then(|axis| title(&axis, "AxisTitle")));
        }
        let series = chart.call_method("SeriesCollection", &[]).ok()?.into_dispatch()?;
        texts.extend(self.items(&series).ok()?.iter().filter_map(|series| series.get_string("Name").ok()));
        Some(texts)
    }

    fn role_for_check(&self, shape: &ComDispatch, name: &str, runs: &[Run]) -> Role {
        let part = self.tag_on(shape, TAG_PART).and_then(|tag| serde_json::from_str::<PartTag>(&tag).ok()).map(|tag| tag.part);
        let place = shape.get_dispatch("PlaceholderFormat").and_then(|p| p.get_i32("Type")).ok();
        // The name Clean Up removes them by.
        if name.starts_with("CC_STICKY") {
            Role::Sticky
        } else if part == Some(Part::Title) || place.is_some_and(|p| TITLES.contains(&p)) {
            Role::Title
        } else if runs.iter().any(|run| run.text.contains(UNFILLED_SOURCE)) {
            // A source line with its words still to be written says nothing yet.
            Role::Furniture
        } else if part == Some(Part::Source) || has_source_line(runs) {
            Role::Footer
        } else if matches!(part, Some(Part::Tracker | Part::Sticker)) || place.is_some_and(|p| FURNITURE.contains(&p)) || self.tag_on(shape, TAG_FIELD).is_some() {
            Role::Furniture
        } else {
            Role::Body
        }
    }

    fn notes_for_check(&self, slide: &ComDispatch) -> Option<String> {
        // Asked for a notes page it does not have, PowerPoint makes one.
        if !slide.get_i32("HasNotesPage").is_ok_and(|v| v != 0) {
            return None;
        }
        let shapes = self.items(&slide.get_dispatch("NotesPage").ok()?.get_dispatch("Shapes").ok()?).ok()?;
        let is_text = |shape: &&ComDispatch| shape.get_dispatch("PlaceholderFormat").and_then(|p| p.get_i32("Type")) == Ok(NOTES_TEXT);
        shapes.iter().find(is_text)?.get_dispatch("TextFrame").ok()?.get_dispatch("TextRange").ok()?.get_string("Text").ok()
    }

    /// What the deck is checked against: its own colors and fonts, and those of the ConsultingCraft theme in use.
    // lean: the first design only; a deck with several is checked against that one.
    pub(crate) fn theme_for_check(&self) -> Result<Theme, HostError> {
        let theme = self.active_presentation()?.get_dispatch("SlideMaster")?.get_dispatch("Theme")?;
        let item = |of: &ComDispatch, method: &str, i: i32| dispatch(of.call_get_with_args(method, &[ComVariant::from_i32(i, self.app.ops())])?, method);
        let scheme = theme.get_dispatch("ThemeColorScheme")?;
        let colors = (1..=12).map(|i| Ok(ole_color_to_rgb(item(&scheme, "Colors", i)?.get_u32("RGB")?))).collect::<Result<_, HostError>>()?;
        let scheme = theme.get_dispatch("ThemeFontScheme")?;
        // The font of the texts first.
        let fonts = ["MinorFont", "MajorFont"].iter().map(|kind| item(&scheme.get_dispatch(kind)?, "Item", 1)?.get_string("Name")).collect::<Result<_, HostError>>()?;
        Ok(theme_of(self.deck_look(), colors, fonts))
    }
}

/// The color of a fill or a text, unless it is one of the theme: a lighter or darker shade of those is the theme's too.
fn own_rgb(color: &ComDispatch) -> Option<u32> {
    if color.get_i32("ObjectThemeColor").is_ok_and(|v| v > 0) {
        return None;
    }
    color.get_u32("RGB").ok().map(ole_color_to_rgb)
}

/// Whether a line of it starts like a source line.
fn has_source_line(runs: &[Run]) -> bool {
    let text = runs.iter().map(|run| run.text.as_str()).collect::<String>().to_lowercase();
    text.split(['\r', '\n', '\u{b}']).any(|line| SOURCE_WORDS.iter().any(|word| line.trim_start().starts_with(word)))
}

fn theme_of(look: Look, mut palette: Vec<u32>, mut fonts: Vec<String>) -> Theme {
    let s = look.style();
    for list in [&s.series[..], &s.split, &[s.gain, s.loss, s.total, s.accent, s.other], &s.tile, &[s.card], &s.section, &s.pattern_colors] {
        palette.extend_from_slice(list);
    }
    palette.extend([s.ground, s.ink, s.soft, s.mark, s.thin, s.axis, s.grid, s.pill.0, s.pill.1]);
    palette.extend(s.areas);
    fonts.extend([&s.font, &s.font_title, &s.font_strong, &s.font_numbers].map(Clone::clone));
    Theme {
        id: look.id().to_string(),
        fonts,
        min_font_pt: 7.0,
        footnote_pt: 7.5,
        palette,
        primary: s.accent,
        surface: s.card,
        border: s.grid,
        background: s.ground,
        text: s.ink,
        text_on_dark: 0xFF_FFFF,
        warning: s.loss,
        danger: s.loss,
        margin_left: MARGIN,
        margin_top: MARGIN,
        margin_right: MARGIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::parts::{paint_on, PartTag, PARTS};

    /// One text box, 9 pt from the left and the top.
    const BOX: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("Size", 12)];

    /// The slide read from a PowerPoint that answers like this, and what was asked of it.
    fn read(
        numbers: &'static [(&'static str, i32)],
        more: &'static [(&'static str, i32)],
        texts: &'static [(&'static str, &'static str)],
    ) -> (Vec<String>, Slide) {
        let (calls, slide) = with_fake(None, &[], |app| {
            let all: Vec<(&str, i32)> = more.iter().chain(numbers).copied().collect();
            fake_says(all.leak(), texts);
            fake_host(app).slide_for_check(app).unwrap()
        });
        (calls.into_iter().map(|call| call.0).collect(), slide)
    }

    fn roles(slide: &Slide) -> Vec<Role> {
        slide.shapes.iter().map(|shape| shape.role).collect()
    }

    #[test]
    fn the_references_slide_is_not_checked() {
        const DECK: &[(&str, i32)] = &[("Count", 1), ("SlideID", 7), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("Size", 12), ("SlideIndex", 1), ("RGB", 255)];
        let found = |texts: &'static [(&'static str, &'static str)]| {
            clear_slide_cache();
            let (_, checked) = with_fake(None, &[], |app| {
                fake_says(DECK, texts);
                fake_host(app).check_the_deck().map(|checked| checked.found.iter().filter(|(slide, _)| slide.is_some()).count())
            });
            checked.unwrap()
        };
        assert!(found(&[("Text", "Mean 4, p = 0.000"), ("Name", "Georgia")]) > 0);
        assert_eq!(found(&[("Text", "Mean 4, p = 0.000"), ("Name", "Georgia"), ("CC_REFSLIDE", "1")]), 0);
    }

    #[test]
    fn a_text_is_read_with_its_font_and_place() {
        let (_, slide) = read(BOX, &[], &[("Text", "54% responded"), ("Name", "Georgia")]);
        let run = Run { text: "54% responded".into(), font: Some("Georgia".into()), size_pt: Some(12.0), rgb: None };
        let shape = Shape { id: 5, name: "Georgia".into(), role: Role::Body, left: 9.0, top: 9.0, width: 0.0, height: 0.0, fill_rgb: None, runs: vec![run], drawn: false };
        assert_eq!(slide.shapes, [shape]);
    }

    #[test]
    fn the_title_is_the_title() {
        assert_eq!(roles(&read(BOX, &[("Type", 1)], &[("Text", "Sales grew")]).1), [Role::Title]);
        assert_eq!(roles(&read(BOX, &[], &[("Text", "Sales grew"), ("CC_PART", r#"{"part":"title","look":"forest"}"#)]).1), [Role::Title]);
    }

    #[test]
    fn a_source_line_is_the_footer() {
        assert_eq!(roles(&read(BOX, &[], &[("Text", "EX-101"), ("CC_PART", r#"{"part":"source","look":"forest"}"#)]).1), [Role::Footer]);
        assert_eq!(roles(&read(BOX, &[], &[("Text", "Note: all patients\rSource: study EX-101")]).1), [Role::Footer]);
        assert_eq!(roles(&read(BOX, &[], &[("Text", "A new resource: the guide")]).1), [Role::Body]);
    }

    #[test]
    fn a_draft_note_is_a_sticky() {
        assert_eq!(roles(&read(BOX, &[], &[("Text", "check this"), ("Name", "CC_STICKY_1")]).1), [Role::Sticky]);
    }

    #[test]
    fn page_numbers_trackers_and_stickers_are_not_what_the_slide_says() {
        assert_eq!(roles(&read(BOX, &[("Type", 13)], &[("Text", "3")]).1), [Role::Furniture]);
        for part in [r#"{"part":"tracker","look":"forest"}"#, r#"{"part":"sticker","look":"forest"}"#] {
            let texts: &'static [(&str, &str)] = vec![("Text", "x"), ("CC_PART", part)].leak();
            assert_eq!(roles(&read(BOX, &[], texts).1), [Role::Furniture], "{part}");
        }
        assert_eq!(roles(&read(BOX, &[], &[("Text", "Market"), ("CC_FIELD", "section:forest")]).1), [Role::Furniture]);
    }

    #[test]
    fn colors_are_read_unless_they_are_those_of_the_theme() {
        const RED: &[(&str, i32)] = &[("Visible", -1), ("RGB", 255)];
        let (_, slide) = read(BOX, RED, &[("Text", "Sales")]);
        assert_eq!((slide.shapes[0].fill_rgb, slide.shapes[0].runs[0].rgb), (Some(0xFF0000), Some(0xFF0000)));
        let (_, slide) = read(RED, &[("ObjectThemeColor", 5), ("Count", 1), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1)], &[("Text", "Sales")]);
        assert_eq!((slide.shapes[0].fill_rgb, slide.shapes[0].runs[0].rgb), (None, None));
    }

    #[test]
    fn what_our_charts_diagrams_and_marks_draw_is_told_apart() {
        assert!(!read(BOX, &[], &[("Text", "12")]).1.shapes[0].drawn);
        for tag in ["CC_ELEMENT_ID", "CC_FIGURE", "CC_INDICATOR"] {
            let texts: &'static [(&str, &str)] = vec![("Text", "12"), (tag, "x")].leak();
            assert!(read(BOX, &[], texts).1.shapes[0].drawn, "{tag}");
        }
    }

    #[test]
    fn title_agenda_and_section_slides_are_known() {
        for said in [("Name", "Georgia"), ("CC_CHAPTER", r#"{"title":"Market"}"#)] {
            let texts: &'static [(&str, &str)] = vec![("Text", "Sales"), said].leak();
            assert!(!read(BOX, &[], texts).1.needs_no_source, "{said:?}");
        }
        let layouts = [("Name", "Title Slide"), ("Name", "Section Header"), ("Name", "Section Slide"), ("Name", "Sub-section Slide")];
        for said in layouts.into_iter().chain([("CC_CHAPTER", "agenda"), ("CC_CHAPTER", "title"), ("CC_SECTION", "cover:forest")]) {
            let texts: &'static [(&str, &str)] = vec![("Text", "Sales"), said].leak();
            assert!(read(BOX, &[], texts).1.needs_no_source, "{said:?}");
        }
    }

    #[test]
    fn hidden_shapes_are_left_out() {
        assert_eq!(read(BOX, &[("Visible", 0)], &[("Text", "Sales")]).1.shapes, []);
    }

    #[test]
    fn a_table_gives_its_cells() {
        let (_, slide) = read(BOX, &[("HasTable", -1), ("Count", 2)], &[("Text", "12.5"), ("Name", "Table 2")]);
        assert_eq!(slide.tables[0].cells, [["12.5", "12.5"], ["12.5", "12.5"]]);
        assert_eq!((slide.tables[0].shape_id, slide.tables[0].name.as_str(), slide.tables.len()), (5, "Table 2", 2));
        assert_eq!(slide.shapes[0].runs, []);
    }

    #[test]
    fn a_chart_gives_its_title_axis_and_series_names() {
        let (_, slide) = read(BOX, &[("HasChart", -1), ("HasTitle", -1), ("HasText", 0)], &[("Text", "Best response"), ("Name", "Placebo")]);
        assert_eq!(slide.charts[0].texts, ["Best response", "Best response", "Best response", "Placebo"]);
        assert_eq!(slide.charts[0].shape_id, 5);
    }

    #[test]
    fn the_notes_are_read() {
        let (_, slide) = read(BOX, &[("HasNotesPage", -1), ("Type", 2)], &[("Text", "Say 54% responded.")]);
        assert_eq!(slide.notes, "Say 54% responded.");
        // Asked for a notes page it does not have, PowerPoint makes one.
        let (calls, slide) = read(BOX, &[("HasNotesPage", 0)], &[("Text", "Sales")]);
        assert_eq!((slide.notes.as_str(), calls.iter().filter(|call| *call == "NotesPage").count()), ("", 0));
    }

    #[test]
    fn a_shape_that_cannot_be_read_is_left_out() {
        let (_, slide) = with_fake(Some(("Left", 1)), &[], |app| {
            fake_says(&[("Count", 2), ("Id", 5), ("Left", 9), ("Top", 9), ("SlideID", 7)], &[]);
            fake_host(app).slide_for_check(app).unwrap()
        });
        assert_eq!(slide.shapes.len(), 1);
    }

    #[test]
    fn the_whole_deck_comes_slide_by_slide_and_nothing_is_changed() {
        clear_slide_cache();
        let (calls, deck) = with_fake(None, &[], |app| {
            fake_says(&[("Count", 2), ("SlideID", 7), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasNotesPage", -1), ("RGB", 255)], &[("Text", "Sales"), ("Name", "Georgia")]);
            let host = fake_host(app);
            host.check_the_deck().unwrap()
        });
        assert_eq!((deck.unread, times(&calls, "Shapes"), deck.found.iter().any(|(slide, _)| *slide == Some(7))), (0, 4, true));
        let changes = ["Add", "Delete", "Paste", "Select", "StartNewUndoEntry", "AddNodes"];
        let changed: Vec<_> = calls.iter().filter(|call| call.0.ends_with('=') || changes.contains(&call.0.as_str())).collect();
        assert!(changed.is_empty(), "{changed:?}");
    }

    #[test]
    fn the_theme_is_that_of_the_deck() {
        let (_, theme) = with_fake(None, &[], |app| {
            fake_says(&[("RGB", 255)], &[("Name", "Georgia")]);
            fake_host(app).theme_for_check().unwrap()
        });
        assert_eq!(theme.fonts.first().map(String::as_str), Some("Georgia"));
        assert!(theme.fonts.contains(&Look::default().style().font));
        assert!(theme.palette.contains(&0xFF0000));
        assert_eq!((theme.min_font_pt, theme.footnote_pt), (7.0, 7.5));
    }

    #[test]
    fn our_own_slide_parts_are_never_off_the_theme() {
        for look in Look::ALL {
            let shapes = PARTS.iter().map(|(part, ..)| {
                let paint = paint_on(PartTag { part: *part, look, is_short: false, ground: None }, (960.0, 540.0));
                let font = Some(paint.font).filter(|font| !font.starts_with('+'));
                let run = Run { text: "word".into(), font, size_pt: Some(paint.size_pt), rgb: Some(paint.text_rgb) };
                Shape { fill_rgb: paint.fill, runs: vec![run], ..Default::default() }
            });
            let slide = Slide { shapes: shapes.collect(), ..Default::default() };
            let settings = Settings { theme: theme_of(look, Vec::new(), Vec::new()), allowed: Vec::new(), compliance: None };
            let off: Vec<_> = check_slide(&settings, &slide, 0).findings.into_iter().filter(|f| ["CONS-FONT-001", "CONS-FONT-002", "CONS-COLOR-001"].contains(&f.rule)).map(|f| f.message).collect();
            assert!(off.is_empty(), "{}: {off:?}", look.id());
        }
    }

    #[test]
    fn a_slide_is_read_with_few_calls() {
        const USUAL: &[(&str, i32)] = &[("Count", 8), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("HasNotesPage", -1), ("RGB", 255)];
        const FULL: &[(&str, i32)] = &[("Count", 20), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("HasNotesPage", -1), ("RGB", 255)];
        // Six of them for each box: its width and height, and the two notes that say what in its text is ours.
        for (numbers, most) in [(USUAL, 850), (FULL, 4_100)] {
            let (calls, slide) = with_fake(None, &[], |app| {
                fake_says(numbers, &[("Text", "Sales grew by 12% in 2025")]);
                let start = std::time::Instant::now();
                let slide = fake_host(app).slide_for_check(app).unwrap();
                println!("fake host: {:?}", start.elapsed());
                slide
            });
            // As many parts in their own format in each box as there are boxes.
            let runs: usize = slide.shapes.iter().map(|s| s.runs.len()).sum();
            println!("{} shapes, {runs} parts of text: {} calls", slide.shapes.len(), calls.len());
            assert!(calls.len() <= most, "{}", calls.len());
        }
    }

    /// One slide with one text box in 5 pt type.
    const SMALL: &[(&str, i32)] = &[("Count", 1), ("SlideID", 7), ("SlideIndex", 1), ("Id", 5), ("Left", 9), ("Top", 9), ("HasTextFrame", -1), ("HasText", -1), ("Size", 5), ("ViewType", 9), ("RGB", 255), ("SlideWidth", 960), ("SlideHeight", 540), ("Width", 50), ("Height", 50), ("Visible", -1), ("Weight", 1), ("Bold", 0), ("Underline", 0), ("Alignment", 1), ("Type", 17), ("FirstSlideNumber", 1)];

    fn done<T>(texts: &'static [(&'static str, &'static str)], run: impl FnOnce(&MacPowerPointHost, &ComDispatch) -> T) -> (Vec<(String, Vec<f64>)>, T) {
        with_fake(None, &[], |app| {
            fake_says(SMALL, texts);
            run(&fake_host(app), app)
        })
    }

    fn puts(calls: &[(String, Vec<f64>)]) -> Vec<(&str, f64)> {
        calls.iter().filter(|call| call.0.ends_with('=')).map(|call| (call.0.as_str(), call.1[0])).collect()
    }

    fn key_of(host: &MacPowerPointHost, rule: &str) -> String {
        let checked = host.check_the_deck().unwrap();
        checked.found.iter().find(|(_, f)| f.rule == rule).unwrap_or_else(|| panic!("no {rule}")).1.key()
    }

    #[test]
    fn a_fix_is_one_step_to_undo_and_changes_only_what_is_named() {
        let (calls, _) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.fix_finding(7, &key_of(host, "CONS-FONT-002")).unwrap());
        assert_eq!(puts(&calls), [("Size=", 7.0)]);
        assert_eq!(times(&calls, "Run"), 1);
    }

    #[test]
    fn a_draft_note_is_removed() {
        let (calls, _) = done(&[("Text", "check"), ("Name", "CC_STICKY_1")], |host, _| host.fix_finding(7, &key_of(host, "CONS-STICKY-001")).unwrap());
        assert_eq!((times(&calls, "Delete"), times(&calls, "Run")), (1, 1));
    }

    #[test]
    fn only_the_hyphen_is_written_again() {
        let (calls, _) = done(&[("Text", "Plan 2025-2030"), ("Name", "Georgia")], |host, _| host.fix_finding(7, &key_of(host, "CONS-DASH-001")).unwrap());
        let at: Vec<&Vec<f64>> = calls.iter().filter(|call| call.0 == "Characters").map(|call| &call.1).collect();
        assert_eq!(at, [&vec![10.0, 1.0]]);
        assert_eq!(puts(&calls), [("Text=", 0.0)]);
    }

    #[test]
    fn a_missing_source_line_is_added() {
        let (calls, result) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.fix_finding(7, &key_of(host, "CONS-FOOTER-001")));
        assert_eq!(result.map_err(|err| err.to_string()), Ok(()));
        assert!(times(&calls, "GotoSlide") == 1 && times(&calls, "AddShape") + times(&calls, "AddTextbox") == 1, "{calls:?}");
    }

    #[test]
    fn a_source_line_not_yet_filled_in_is_not_one() {
        let texts: &'static [(&str, &str)] = &[("Text", "Note: What the reader must know\rSource: Where the numbers come from"), ("CC_PART", r#"{"part":"source","look":"forest"}"#)];
        assert_eq!(roles(&read(BOX, &[], texts).1), [Role::Furniture]);
    }

    #[test]
    fn an_edge_a_font_and_a_colour_are_put_right() {
        let change = |change: Change| puts(&done(&[("Text", "Sales"), ("Name", "Comic Sans")], |host, slide| host.apply_change(slide, Some(5), &change).unwrap()).0)
            .into_iter().map(|(name, value)| (name.to_string(), value)).collect::<Vec<_>>();
        assert_eq!(change(Change::Edge { top: true, to: 40.0 }), [("Top=".to_string(), 40.0)]);
        assert_eq!(change(Change::Edge { top: false, to: 12.0 }), [("Left=".to_string(), 12.0)]);
        assert_eq!(change(Change::Font { from: "Comic Sans".into(), to: "+mn-lt" }), [("Name=".to_string(), 0.0)]);
        assert_eq!(change(Change::Font { from: "Arial".into(), to: "+mn-lt" }), []);
        // RGB 255 in PowerPoint is red.
        assert_eq!(change(Change::Color { from: 0xFF0000, to: 0x00FF00, fill: false }), [("RGB=".to_string(), 65280.0)]);
        assert_eq!(change(Change::Color { from: 0xFF0000, to: 0x0000FF, fill: true }), [("RGB=".to_string(), 16_711_680.0)]);
        assert_eq!(change(Change::Color { from: 0x123456, to: 0x0000FF, fill: false }), []);
    }

    #[test]
    fn a_finding_that_is_gone_is_not_fixed() {
        let (calls, result) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.fix_finding(7, "CONS-DASH-001|5|0"));
        assert!(matches!(result, Err(HostError::Hint(_))), "{result:?}");
        assert_eq!((puts(&calls), times(&calls, "Run")), (vec![], 0));
    }

    #[test]
    fn an_ignored_finding_is_kept_in_the_file_and_no_longer_listed() {
        let (calls, _) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.ignore_finding(Some(7), "CONS-FOOTER-001|0|cbf29ce484222325").unwrap());
        assert_eq!((times(&calls, "Add"), times(&calls, "Run")), (1, 1));
        let (_, checked) = done(&[("Text", "Sales"), ("Name", "Georgia"), ("CC_IGNORED", r#"["CONS-FOOTER-001|0|cbf29ce484222325"]"#)], |host, _| host.check_the_deck().unwrap());
        assert_eq!((checked.ignored, checked.found.iter().any(|(_, f)| f.rule == "CONS-FOOTER-001")), (1, false));
        assert!(checked.found.iter().any(|(slide, f)| f.rule == "CONS-FONT-002" && *slide == Some(7)));
    }

    #[test]
    fn a_tint_of_ours_is_a_color_of_the_theme() {
        const TINTED: &[(&str, i32)] = &[("Visible", -1), ("RGB", 255), ("Type", 1)];
        let made: &[(&str, &str)] = &[("Text", "Sales"), ("CC_TINT", r#"{"base":{"slot":5},"pct":60,"rgb":16711680}"#)];
        assert_eq!(read(BOX, TINTED, made).1.shapes[0].fill_rgb, None);
        // Painted over since, the note says nothing.
        let old: &[(&str, &str)] = &[("Text", "Sales"), ("CC_TINT", r#"{"base":{"slot":5},"pct":60,"rgb":255}"#)];
        assert_eq!(read(BOX, TINTED, old).1.shapes[0].fill_rgb, Some(0xFF0000));
    }

    #[test]
    fn our_list_in_a_source_line_is_not_checked_or_changed() {
        const LINE: &[(&str, &str)] = &[
            ("Text", "Years 2001-2005\r1. Global burden, 2001-2005: a proven analysis"),
            ("Name", "Georgia"),
            ("CC_REFLIST", "1. Global burden, 2001-2005: a proven analysis"),
            ("CC_PART", r#"{"part":"source","look":"forest"}"#),
        ];
        let (_, slide) = read(BOX, &[], LINE);
        assert_eq!(roles(&slide), [Role::Footer]);
        assert!(slide.shapes[0].runs[0].text.starts_with("Years 2001-2005\r") && !slide.shapes[0].runs[0].text.contains("proven"));
        // Only the range that the user wrote.
        let (calls, _) = done(LINE, |host, _| host.fix_finding(7, &key_of(host, "CONS-DASH-001")).unwrap());
        let at: Vec<&Vec<f64>> = calls.iter().filter(|call| call.0 == "Characters").map(|call| &call.1).collect();
        assert_eq!(at, [&vec![11.0, 1.0]]);
    }

    #[test]
    fn a_raised_number_of_ours_is_not_part_of_the_figure_before_it() {
        const CITED: &[(&str, &str)] = &[("Text", "p = 0.0001"), ("Name", "Georgia"), ("CC_CITE", r#"[{"refIds":["r1"],"lastRendered":"1"}]"#)];
        let text = |superscript: &'static [(&'static str, i32)]| read(BOX, superscript, CITED).1.shapes[0].runs[0].text.clone();
        assert_eq!(text(&[("Superscript", -1)]), "p = 0.000\u{2063}");
        assert_eq!(text(&[("Superscript", 0)]), "p = 0.0001", "what is not raised is the user's");
        let (calls, _) = with_fake(None, &[], |app| {
            fake_says([SMALL, &[("Superscript", -1)]].concat().leak(), CITED);
            let host = fake_host(app);
            host.fix_finding(7, &key_of(&host, "MLR-PVAL-001")).unwrap();
        });
        let at: Vec<&Vec<f64>> = calls.iter().filter(|call| call.0 == "Characters").map(|call| &call.1).collect();
        assert_eq!(at, [&vec![3.0, 7.0]]);
    }

    #[test]
    fn ignoring_or_fixing_one_slide_does_not_rescan_untouched_slides() {
        clear_slide_cache();
        // Second call to check_the_deck reuses the cached SlideCheck instead of re-reading shapes.
        let (first_calls, _) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.check_the_deck().unwrap());
        let (second_calls, _) = done(&[("Text", "Sales"), ("Name", "Georgia")], |host, _| host.check_the_deck().unwrap());
        assert!(times(&first_calls, "HasTextFrame") > 0);
        assert_eq!(times(&second_calls, "HasTextFrame"), 0, "cached check must not re-scan slide shapes");

        // Invalidating slide 1 keeps slide 2 cached.
        clear_slide_cache();
        SLIDE_CACHE.with_borrow_mut(|(deck, map)| {
            *deck = String::new();
            map.insert(1, SlideCheck::default());
            map.insert(2, SlideCheck::default());
        });
        invalidate_slide(1);
        SLIDE_CACHE.with_borrow(|(_, map)| {
            assert!(!map.contains_key(&1));
            assert!(map.contains_key(&2));
        });
        clear_slide_cache();
    }
}
