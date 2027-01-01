//! What changes text in the whole deck: the decimal symbol, the proofing language and the font. And symbols to type.

use crate::com::{ComDispatch, ComVariant};
use crate::deck::TAG_FIELD;
use crate::dialog::{Answer, Dialog, DialogField, NumberRow, Row};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::references_slide::TAG_REFPAGE;
use crate::{hint, reason};
use cc_charts::decorations::switch_decimals;
use cc_core::ooxml::THINKCELL_TAG;
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, CompiledShape};
use cc_core::decimals::{likely_mode, number_switches, DecimalMode, NumberSwitch};
use cc_office_com::HostError;
use cc_ooxml::TAG_ELEMENT_ID;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

/// PowerPoint's numbers for the languages it can check.
const LANGUAGES: [(&str, i32); 23] = [
    ("English (US)", 1033),
    ("English (UK)", 2057),
    ("Catalan", 1027),
    ("Chinese (Simplified)", 2052),
    ("Czech", 1029),
    ("Danish", 1030),
    ("Dutch", 1043),
    ("Finnish", 1035),
    ("French", 1036),
    ("German", 1031),
    ("Greek", 1032),
    ("Hungarian", 1038),
    ("Italian", 1040),
    ("Japanese", 1041),
    ("Norwegian", 1044),
    ("Polish", 1045),
    ("Portuguese (Brazil)", 1046),
    ("Portuguese (Portugal)", 2070),
    ("Romanian", 1048),
    ("Spanish", 3082),
    ("Swedish", 1053),
    ("Turkish", 1055),
    ("No proofing", 1024),
];

const PP_SELECTION_TEXT: i32 = 3;
const MSO_GROUP: i32 = 6;
/// How much of the text around a number is shown, in letters on each side.
const AROUND: usize = 24;
/// The same for the sentence of a number, up to the last whole word.
const WORDS: usize = 40;
/// How much of a title a new font is shown with, in letters.
const SAMPLE: usize = 60;

/// A line of the preview: the number before and after, and the words around it.
pub(crate) fn row(slide: usize, text: &str, number: &NumberSwitch) -> (String, NumberRow) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = number.at + number.old.len();
    let row = NumberRow {
        place: format!("Slide {slide}"),
        before: turned(&short(&turned(&String::from_utf16_lossy(&units[..number.at])))),
        old: number.old.clone(),
        after: short(&String::from_utf16_lossy(&units[end..])),
        new: number.new.clone(),
    };
    let (from, to) = (number.at.saturating_sub(AROUND), (end + AROUND).min(units.len()));
    // A cut may go through the two halves of an emoji.
    let part = String::from_utf16_lossy(&units[from..to]).replace('\u{fffd}', "").replace(char::is_control, " ");
    let change = format!("Slide {slide}:  {} → {}", number.old, number.new);
    if part.trim() == number.old {
        return (change, row);
    }
    let dots = |is_cut| if is_cut { "…" } else { "" };
    (format!("{change}   in “{}{}{}”", dots(from > 0), part.trim(), dots(to < units.len())), row)
}

/// Back to front.
fn turned(text: &str) -> String {
    text.chars().rev().collect()
}

/// The first words of the first paragraph.
fn short(text: &str) -> String {
    let line = text.split(['\r', '\n']).next().unwrap_or_default().replace(char::is_control, " ");
    let words = first_words(&line, WORDS);
    if words == line { line } else { format!("{words}…") }
}

/// The rows that were left ticked.
pub(crate) fn ticked(answer: &Answer, key: &str) -> Vec<usize> {
    answer.values.get(key).map(|rows| rows.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default()
}

/// The labels of a chart that are written in another way now.
pub(crate) fn chart_rows(slide: usize, title: &str, before: &[CompiledShape], after: &[CompiledShape]) -> Vec<(String, NumberRow)> {
    let pairs = before.iter().zip(after).filter_map(|(b, a)| Some((b.text.as_ref()?, a.text.as_ref()?)));
    let place = format!("Slide {slide}, {title}");
    pairs.filter(|(b, a)| b != a).map(|(b, a)| (format!("{place}:  {b} → {a}"), NumberRow { place: place.clone(), old: b.clone(), new: a.clone(), ..NumberRow::default() })).collect()
}

fn dialog_id(mode: DecimalMode) -> &'static str {
    if mode == DecimalMode::DotToComma { "decimal_comma" } else { "decimal_point" }
}

pub(crate) fn decimal_question(mode: DecimalMode, numbers: Vec<(String, NumberRow)>, labels: Vec<(String, NumberRow)>) -> Dialog {
    let is_comma = mode == DecimalMode::DotToComma;
    let example = if is_comma { "1,234.56 becomes 1.234,56." } else { "1.234,56 becomes 1,234.56." };
    let text = match (numbers.is_empty(), labels.is_empty()) {
        (true, true) => format!("{example} No number on the slides is written that way. New charts will follow."),
        (false, _) => format!("{example} Untick what should stay as it is."),
        (true, false) => example.into(),
    };
    let list = |key, kind, label, all: Vec<(String, NumberRow)>| {
        let (options, rows) = all.into_iter().map(|(text, row)| (text, Row::Number(row))).unzip();
        DialogField { key, kind, label, options, rows, ..Default::default() }
    };
    Dialog {
        id: dialog_id(mode),
        title: String::from(if is_comma { "Switch to Decimal Comma" } else { "Switch to Decimal Point" }),
        text,
        ok: "Switch",
        also: if is_comma { "To Point Instead" } else { "To Comma Instead" },
        fields: [list("texts", "list", "Texts", numbers), list("charts", "lines", "Charts", labels)].into_iter().filter(|f| !f.options.is_empty()).collect(),
        ask: "Switch the whole deck to the decimal **{comma}**",
        words: [("comma", String::from(if is_comma { "comma" } else { "point" }))].into(),
        busy: "Switching to the decimal **{comma}**",
        ..Default::default()
    }
}

/// How many letters of a text are in each font.
type Fonts = BTreeMap<String, i32>;

/// Which of these fonts has the most letters, and how many texts use each of them.
fn most_used(names: &[String], texts: &[Fonts]) -> (usize, Vec<usize>) {
    let letters = |name: &String| texts.iter().filter_map(|fonts| fonts.get(name)).sum::<i32>();
    // The last of equals is the largest, so from the end.
    let first = (0..names.len()).rev().max_by_key(|i| letters(&names[*i])).unwrap_or(0);
    (first, names.iter().map(|name| texts.iter().filter(|fonts| fonts.contains_key(name)).count()).collect())
}

/// As many whole words as fit into this many letters.
fn first_words(text: &str, most: usize) -> &str {
    let Some((end, next)) = text.char_indices().nth(most) else { return text };
    let cut = &text[..end];
    let words = if next == ' ' { cut } else { cut.rsplit_once(' ').map_or(cut, |(words, _)| words) };
    if words.trim().is_empty() { cut } else { words }
}

/// `title` is the one of the slide in view: a line to show the new font with.
pub(crate) fn font_question(names: Vec<String>, texts: &[Fonts], title: Option<String>) -> Dialog {
    let (first, counts) = most_used(&names, texts);
    let first = names.get(first).cloned().unwrap_or_default();
    let field = |key, kind, label, options, counts| DialogField { key, kind, label, value: first.clone(), options, counts, ..Default::default() };
    let title = title.map(|title| first_words(title.replace(char::is_control, " ").trim(), SAMPLE).to_string());
    Dialog {
        id: "font",
        title: "Replace Font".into(),
        text: "Replaces a font in the whole deck: slides, charts, tables, masters and the theme.".into(),
        ok: "Replace",
        fields: vec![field("old", "choice", "Replace", names.clone(), counts), field("new", "font", "With", names, Vec::new())],
        ask: "Replace {old} with {new} in the whole deck",
        words: title.filter(|title| !title.is_empty()).map(|title| ("sample", title)).into_iter().collect(),
        busy: "Replacing **{old}** with **{new}**. This takes a few seconds.",
        ..Default::default()
    }
}

/// "12 think-cell charts stay as they are." A tool that changes the whole deck leaves out what think-cell made.
fn stay(charts: usize) -> String {
    match charts {
        0 => "What think-cell made stays as it is.".into(),
        1 => "1 think-cell chart stays as it is.".into(),
        _ => format!("{charts} think-cell charts stay as they are."),
    }
}

/// Puts the tick into a question with which what think-cell made is changed too, and the words before it.
fn with_theirs(mut dialog: Dialog, ask: &'static str, kept: String) -> Dialog {
    dialog.ask = ask;
    dialog.words.insert("kept", kept);
    dialog.fields.push(DialogField { key: "theirs", kind: "check", label: "Change them too", value: "false".into(), ..Default::default() });
    dialog
}

fn is_for_theirs(answer: &Answer) -> bool {
    answer.values.get("theirs").is_some_and(|v| v == "true")
}

impl MacPowerPointHost {
    /// Whether think-cell made this shape.
    // lean: a tag of theirs without a value reads as none; go through the names of the tags if that turns out to happen.
    fn is_theirs(&self, shape: &ComDispatch) -> bool {
        self.tag_on(shape, THINKCELL_TAG).is_some()
    }

    /// The shapes in a group and the cells of a table, as `leaves` gives them: either those that think-cell made or all
    /// others. One of theirs that cannot be opened is left out.
    fn leaves_of(&self, shape: &ComDispatch, theirs: bool) -> Result<Vec<ComDispatch>, HostError> {
        if self.is_theirs(shape) {
            return Ok(if theirs { self.leaves(shape).unwrap_or_default() } else { Vec::new() });
        }
        if shape.get_i32("Type") != Ok(MSO_GROUP) {
            return if theirs { Ok(Vec::new()) } else { self.leaves(shape) };
        }
        let mut leaves = Vec::new();
        for item in self.items(&shape.get_dispatch("GroupItems")?)? {
            leaves.extend(self.leaves_of(&item, theirs)?);
        }
        Ok(leaves)
    }

    /// Whether think-cell made anything on these slides, numbered from 1.
    pub(crate) fn has_theirs_on(&self, numbers: &[usize]) -> Result<bool, HostError> {
        for (i, (_, slide)) in self.slides()?.iter().enumerate() {
            if numbers.contains(&(i + 1)) {
                for shape in self.items(&slide.get_dispatch("Shapes")?)? {
                    if !self.leaves_of(&shape, true)?.is_empty() {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// How many charts think-cell has on the slides. `None` when nothing on them is its.
    fn their_charts(&self) -> Result<Option<usize>, HostError> {
        let (mut charts, mut any) = (0, false);
        for (_, slide) in self.slides()? {
            for shape in self.items(&slide.get_dispatch("Shapes")?)? {
                let theirs = self.leaves_of(&shape, true)?;
                any |= !theirs.is_empty();
                charts += theirs.iter().filter(|leaf| leaf.get_i32("HasChart").is_ok_and(|v| v != 0)).count();
            }
        }
        Ok(any.then_some(charts))
    }

    /// The fonts of each text that think-cell made, on the slides and the masters: `Fonts.Replace` reaches all of them.
    fn their_fonts(&self) -> Result<Vec<Fonts>, HostError> {
        let mut places: Vec<ComDispatch> = self.slides()?.into_iter().map(|(_, slide)| slide).collect();
        places.extend(self.masters()?);
        let mut texts = Vec::new();
        for place in places {
            for shape in self.items(&place.get_dispatch("Shapes")?)? {
                texts.extend(self.leaves_of(&shape, true)?.iter().filter_map(|leaf| self.fonts_of(leaf)));
            }
        }
        Ok(texts)
    }

    /// `None` for a shape without text, and one that cannot be read is only missing in a count.
    fn fonts_of(&self, leaf: &ComDispatch) -> Option<Fonts> {
        leaf.get_i32("HasTextFrame").ok().filter(|has| *has != 0)?;
        self.fonts_in(&leaf.get_dispatch("TextFrame").ok()?.get_dispatch("TextRange").ok()?).ok()
    }

    /// The texts of these shapes, also those in groups and tables; think-cell's only if asked for.
    ///
    /// PowerPoint's own charts are left out: setting a language there takes the format off the title.
    fn text_ranges(&self, shapes: &ComDispatch, theirs_too: bool) -> Result<Vec<ComDispatch>, HostError> {
        let mut texts = Vec::new();
        for shape in self.items(shapes)? {
            let mut leaves = self.leaves_of(&shape, false)?;
            if theirs_too {
                leaves.extend(self.leaves_of(&shape, true)?);
            }
            let leaves = leaves.into_iter().filter(|leaf| leaf.get_i32("HasTextFrame").is_ok_and(|v| v != 0));
            texts.extend(leaves.filter_map(|leaf| leaf.get_dispatch("TextFrame2").ok()?.get_dispatch("TextRange").ok()));
        }
        Ok(texts)
    }

    /// The texts on a slide that can hold numbers, those of think-cell or all others. Charts and what follows the deck write
    /// their own numbers, and our references stay as they are: a DOI with a comma leads nowhere.
    fn written_texts(&self, slide: &ComDispatch, theirs: bool) -> Result<Vec<(ComDispatch, String)>, HostError> {
        let mut texts = Vec::new();
        for shape in self.items(&slide.get_dispatch("Shapes")?)? {
            if [TAG_ELEMENT_ID, TAG_FIELD].iter().any(|tag| self.tag_on(&shape, tag).is_some()) {
                continue;
            }
            for leaf in self.leaves_of(&shape, theirs)? {
                if self.tag_on(&leaf, TAG_REFPAGE).is_some() {
                    continue;
                }
                let Some(range) = leaf.get_dispatch("TextFrame").and_then(|f| f.get_dispatch("TextRange")).ok() else { continue };
                let own = self.without_ours(&leaf, &range)?;
                let text = own.map_or_else(|| range.get_string("Text").unwrap_or_default(), |parts| parts.concat());
                if text.contains(|c: char| c.is_ascii_digit()) {
                    texts.push((range, text));
                }
            }
        }
        Ok(texts)
    }

    /// The same of all slides, with the place of each slide.
    fn deck_texts(&self) -> Result<Vec<(usize, String)>, HostError> {
        let mut texts = Vec::new();
        for (i, (_, slide)) in self.slides()?.iter().enumerate() {
            texts.extend(self.written_texts(slide, false)?.into_iter().map(|(_, text)| (i + 1, text)));
        }
        Ok(texts)
    }

    /// Lists every number that would change. Without a `mode`, the deck is switched to the way it is not written in.
    pub(crate) fn decimal_dialog(&self, mode: Option<DecimalMode>) -> Result<Dialog, HostError> {
        let (slides, texts) = (self.slides()?, self.deck_texts()?);
        let mode = mode.unwrap_or_else(|| {
            if self.has_decimal_comma() { DecimalMode::CommaToDot } else { likely_mode(texts.iter().map(|t| t.1.as_str())) }
        });
        let numbers = texts.iter().flat_map(|(slide, text)| number_switches(text, mode).into_iter().map(|n| row(*slide, text, &n))).collect();
        let mut labels = Vec::new();
        for (i, (slide_id, _)) in slides.iter().enumerate() {
            for (model, ds) in self.charts_on(*slide_id)? {
                let data = extract_series_from_datasheet(&ds);
                let mut switched = model.clone();
                switch_decimals(&mut switched, mode);
                let [before, after] = [&model, &switched].map(|m| compile_sequence_chart(m, &data, None).overlay_shapes);
                labels.extend(chart_rows(i + 1, &model.title, &before, &after));
            }
        }
        self.asked.borrow_mut().texts = texts;
        let mut dialog = decimal_question(mode, numbers, labels);
        if let Some(charts) = self.their_charts()? {
            dialog.text = dialog.text.replace("No number", "No other number");
            dialog = with_theirs(dialog, "Switch the whole deck to the decimal **{comma}**. {kept} {theirs}", stay(charts));
        }
        Ok(dialog)
    }

    pub(crate) fn switch_deck_decimals(&self, answer: &Answer, mode: DecimalMode) -> Result<(), HostError> {
        let ops = self.app.ops();
        // Before anything changes: it is refused in a deck of a newer version.
        self.may_write_settings()?;
        // The ticks count the numbers, so one more or less would change the wrong ones.
        if self.asked.borrow().texts != self.deck_texts()? {
            return Err(hint("The texts have changed since you were asked. Choose Decimal Symbol again."));
        }
        let ticked: BTreeSet<usize> = ticked(answer, "texts").into_iter().collect();
        let (their_charts, theirs_too) = (self.their_charts()?, is_for_theirs(answer));
        // Letter by letter, so that every part of the number keeps its format.
        let switch = |range: &ComDispatch, number: &NumberSwitch| -> Result<(), HostError> {
            for (i, new) in number.new.char_indices().filter(|(_, c)| !c.is_ascii_digit()) {
                let at = [number.at + i + 1, 1].map(|v| ComVariant::from_i32(v as i32, ops));
                dispatch(range.call_get_with_args("Characters", &at)?, "Characters")?.put_prop("Text", ComVariant::from_str(&new.to_string(), ops))?;
                self.count_edit();
            }
            Ok(())
        };
        // The place of the next number in the list of the question.
        let next = Cell::new(0);
        let left = RefCell::new(None);
        let on_slide = |_, slide_id, slide: &ComDispatch| {
            for (range, text) in self.written_texts(slide, false)? {
                for number in number_switches(&text, mode) {
                    if ticked.contains(&next.replace(next.get() + 1)) {
                        switch(&range, &number)?;
                    }
                }
            }
            // Theirs are not in the list: with the tick all of them change.
            if theirs_too {
                for (range, text) in self.written_texts(slide, true)? {
                    number_switches(&text, mode).iter().try_for_each(|number| switch(&range, number))?;
                }
            }
            let not_drawn = self.change_charts_on(slide_id, |model| {
                switch_decimals(model, mode);
                true
            })?;
            left.replace_with(|before| not_drawn.or(before.take()));
            Ok(())
        };
        self.job(on_slide, || {
            let mut settings = self.settings();
            let (name, [decimal, thousands]) = if mode == DecimalMode::DotToComma { ("comma", [",", "."]) } else { ("point", [".", ","]) };
            (settings.decimal_separator, settings.thousands_separator) = (decimal.into(), thousands.into());
            self.write_settings(&settings)?;
            let kept = their_charts.filter(|_| !theirs_too).map(|charts| format!(" {}", stay(charts))).unwrap_or_default();
            let more = left.take().map(|why| format!(" {}", reason(&why))).unwrap_or_default();
            Ok(format!("The deck is switched to the decimal {name}.{kept}{more}"))
        })
    }

    pub(crate) fn language_dialog(&self) -> Dialog {
        let now = self.active_presentation().and_then(|deck| deck.get_i32("DefaultLanguageID")).unwrap_or(0);
        let options = LANGUAGES.map(|l| l.0.to_string()).to_vec();
        let value = LANGUAGES.iter().find(|l| l.1 == now).map_or(LANGUAGES[0].0, |l| l.0).into();
        let dialog = Dialog {
            id: "language",
            title: "Proofing Language".into(),
            text: "Sets the language of the spelling check for all text: slides, notes, tables, masters and ConsultingCraft charts.".into(),
            ok: "Apply",
            fields: vec![DialogField { key: "language", kind: "choice", label: "Language", value, options, ..Default::default() }],
            ask: "Check the spelling of the whole deck as {language}",
            busy: "Setting the language of the spelling check to **{language}**",
            ..Default::default()
        };
        // Without the count there is no tick, and theirs stay.
        match self.their_charts().ok().flatten() {
            Some(charts) => with_theirs(dialog, "Check the spelling as {language} in the whole deck. {kept} {theirs}", stay(charts)),
            None => dialog,
        }
    }

    pub(crate) fn set_language(&self, answer: &Answer) -> Result<(), HostError> {
        let Some((language_name, id)) = LANGUAGES.iter().find(|l| Some(l.0) == answer.values.get("language").map(String::as_str)) else { return Ok(()) };
        let (their_charts, theirs_too) = (self.their_charts()?, is_for_theirs(answer));
        let speak = |place: &ComDispatch| {
            for text in self.text_ranges(&place.get_dispatch("Shapes")?, theirs_too)? {
                let was = text.get_i32("LanguageID");
                if was != Ok(*id) {
                    text.put_prop("LanguageID", ComVariant::from_i32(*id, self.app.ops()))?;
                    // An empty text may not take one.
                    if text.get_i32("LanguageID") != was {
                        self.count_edit();
                    }
                }
            }
            Ok(())
        };
        let on_slide = |_, _, slide: &ComDispatch| {
            if slide.get_i32("HasNotesPage").is_ok_and(|v| v != 0) {
                speak(&slide.get_dispatch("NotesPage")?)?;
            }
            speak(slide)
        };
        self.job(on_slide, || {
            self.masters()?.iter().try_for_each(speak)?;
            let _ = self.active_presentation()?.put_prop("DefaultLanguageID", ComVariant::from_i32(*id, self.app.ops()));
            let kept = their_charts.filter(|_| !theirs_too).map(|charts| format!(" {}", stay(charts))).unwrap_or_default();
            Ok(format!("The spelling of the whole deck is now checked as {language_name}.{kept}"))
        })
    }

    /// The slide masters and their layouts.
    fn masters(&self) -> Result<Vec<ComDispatch>, HostError> {
        let mut masters = Vec::new();
        for design in self.items(&self.active_presentation()?.get_dispatch("Designs")?)? {
            let master = design.get_dispatch("SlideMaster")?;
            masters.extend(self.items(&master.get_dispatch("CustomLayouts")?)?);
            masters.push(master);
        }
        Ok(masters)
    }

    pub(crate) fn font_dialog(&self) -> Result<Dialog, HostError> {
        let fonts = self.items(&self.active_presentation()?.get_dispatch("Fonts")?)?;
        let mut names: Vec<String> = fonts.iter().filter_map(|font| font.get_string("Name").ok()).collect();
        names.sort();
        names.dedup();
        let title = || self.current_slide()?.get_dispatch("Shapes")?.get_dispatch("Title")?.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.get_string("Text");
        let dialog = font_question(names.clone(), &self.fonts_by_text()?, title().ok());
        let (theirs, charts) = (self.their_fonts()?, self.their_charts()?);
        if theirs.is_empty() && charts.is_none() {
            return Ok(dialog);
        }
        let (_, counts) = most_used(&names, &theirs);
        let used = names.iter().zip(counts).filter(|(_, count)| *count > 0).map(|(name, count)| format!("{name} in {count} place{}", if count == 1 { "" } else { "s" }));
        let used: Vec<String> = used.collect();
        let kept = if used.is_empty() { stay(charts.unwrap_or_default()) } else { format!("Text of think-cell that would change too: {}.", used.join(", ")) };
        Ok(with_theirs(dialog, "Replace {old} with {new} in the whole deck. {kept} {theirs}", kept))
    }

    /// The fonts of each text on the slides.
    fn fonts_by_text(&self) -> Result<Vec<Fonts>, HostError> {
        let mut texts = Vec::new();
        for (_, slide) in self.slides()? {
            for shape in self.items(&slide.get_dispatch("Shapes")?)? {
                texts.extend(self.leaves(&shape)?.iter().filter_map(|leaf| self.fonts_of(leaf)));
            }
        }
        Ok(texts)
    }

    /// PowerPoint gives no name for a text in several fonts. Only then each part of it is asked.
    fn fonts_in(&self, text: &ComDispatch) -> Result<Fonts, HostError> {
        let letters = text.get_i32("Length")?;
        if letters == 0 {
            return Ok(Fonts::new());
        }
        let name = text.get_dispatch("Font")?.get_string("Name")?;
        if !name.is_empty() {
            return Ok([(name, letters)].into());
        }
        let mut fonts = Fonts::new();
        for run in self.runs(text)? {
            *fonts.entry(run.get_dispatch("Font")?.get_string("Name")?).or_default() += run.get_i32("Length")?;
        }
        Ok(fonts)
    }

    pub(crate) fn replace_font(&self, answer: &Answer) -> Result<(), HostError> {
        let ops = self.app.ops();
        let (Some(old), Some(new)) = (answer.values.get("old"), answer.values.get("new")) else { return Ok(()) };
        if old == new || old.is_empty() || new.is_empty() {
            return Err(hint("Choose another font to put in its place."));
        }
        // Before anything changes: a slide that cannot be read would leave the deck in both fonts.
        for (slide_id, _) in self.slides()? {
            self.charts_on(slide_id)?;
        }
        // `Fonts.Replace` cannot leave a shape out, so theirs stay only if none of them is in the old font.
        let theirs_too = is_for_theirs(answer);
        if !theirs_too && self.their_fonts()?.iter().any(|fonts| fonts.contains_key(old)) {
            return Err(hint(&format!("The font {old} is also in text of think-cell, and PowerPoint replaces a font everywhere at once, so nothing was changed. To change that text too, tick “Change them too”.")));
        }
        let kept = self.their_charts()?.filter(|_| !theirs_too).map(|charts| format!(" {}", stay(charts))).unwrap_or_default();
        let deck = self.active_presentation()?;
        self.edit_step(|| {
            // Text in the font of the theme follows the theme.
            for design in self.items(&deck.get_dispatch("Designs")?)? {
                let fonts = design.get_dispatch("SlideMaster")?.get_dispatch("Theme")?.get_dispatch("ThemeFontScheme")?;
                for kind in ["MajorFont", "MinorFont"] {
                    let latin = dispatch(fonts.get_dispatch(kind)?.call_get_with_args("Item", &[ComVariant::from_i32(1, ops)])?, "ThemeFont")?;
                    if latin.get_string("Name").as_ref() == Ok(old) {
                        latin.put_prop("Name", ComVariant::from_str(new, ops))?;
                    }
                }
            }
            deck.get_dispatch("Fonts")?.call_method("Replace", &[ComVariant::from_str(old, ops), ComVariant::from_str(new, ops)])?;
            for (_, slide) in self.slides()? {
                let shapes = self.items(&slide.get_dispatch("Shapes")?)?;
                for shape in shapes.iter().filter(|s| s.get_i32("HasChart").is_ok_and(|v| v != 0) && (theirs_too || !self.is_theirs(s))) {
                    self.replace_chart_font(&shape.get_dispatch("Chart")?, old, new);
                }
            }
            self.change_charts(|_, model| {
                let is_old = model.font() == old.as_str();
                if is_old {
                    model.font_name = new.clone();
                }
                is_old
            })
        })?;
        self.offer_undo(&format!("“{old}” is now “{new}” in the whole deck.{kept}"));
        Ok(())
    }

    /// `Fonts.Replace` reaches the titles of a chart, but not the words and numbers PowerPoint writes itself. Part by part,
    /// because a font set for the chart as a whole takes the format off its title.
    fn replace_chart_font(&self, chart: &ComDispatch, old: &str, new: &str) {
        let ops = self.app.ops();
        let get = |name: &str, i: i32| chart.call_get_with_args(name, &[ComVariant::from_i32(i, ops)]).ok()?.into_dispatch();
        let all_series = chart.call_method("SeriesCollection", &[]).ok().and_then(|s| s.into_dispatch());
        let series = all_series.and_then(|s| self.items(&s).ok()).unwrap_or_default();
        let labels = series.iter().filter_map(|s| s.call_method("DataLabels", &[]).ok()?.into_dispatch());
        let axes = [1, 2].into_iter().filter_map(|i| get("Axes", i)?.get_dispatch("TickLabels").ok());
        for part in labels.chain(axes).chain(chart.get_dispatch("Legend").ok()) {
            let Ok(font) = part.get_dispatch("Font") else { continue };
            if font.get_string("Name").as_deref() == Ok(old) {
                let _ = font.put_prop("Name", ComVariant::from_str(new, ops));
            }
        }
    }

    /// Types a symbol where the cursor is, or after the text of the selected shape.
    pub(crate) fn insert_symbol(&self, symbol: &str) -> Result<(), HostError> {
        let ops = self.app.ops();
        let selection = self.active_window()?.get_dispatch("Selection")?;
        let Ok(text) = selection.get_dispatch("TextRange") else { return Err(hint("Click into a text first, then choose the symbol.")) };
        let symbol = ComVariant::from_str(symbol, ops);
        self.edit_step(|| {
            if selection.get_i32("Type")? != PP_SELECTION_TEXT {
                return text.call_method("InsertAfter", &[symbol]).map(drop);
            }
            text.put_prop("Text", symbol)?;
            let end = [2, 0].map(|v| ComVariant::from_i32(v, ops));
            dispatch(text.call_get_with_args("Characters", &end)?, "Characters")?.call_method("Select", &[]).map(drop)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_says, times, with_fake};
    use crate::overlay_bridge::tests::NOTES;

    #[test]
    fn a_row_shows_the_number_and_the_words_around_it() {
        let rows = |text: &str| -> Vec<String> { number_switches(text, DecimalMode::DotToComma).iter().map(|n| row(3, text, n).0).collect() };
        assert_eq!(rows("1,234.56"), ["Slide 3:  1,234.56 → 1.234,56"], "nothing to add when the number stands alone");
        assert_eq!(rows("Up 1.5%\rand 2.5x"), ["Slide 3:  1.5 → 1,5   in “Up 1.5% and 2.5x”", "Slide 3:  2.5 → 2,5   in “Up 1.5% and 2.5x”"]);
        assert_eq!(
            rows("In the first quarter 🚀 revenue rose to $1.5bn, which is more than anybody expected"),
            ["Slide 3:  1.5 → 1,5   in “…ter 🚀 revenue rose to $1.5bn, which is more than a…”"]
        );
    }

    #[test]
    fn a_number_stands_in_its_sentence() {
        let rows = |text: &str| -> Vec<[String; 5]> {
            let rows = number_switches(text, DecimalMode::DotToComma).into_iter().map(|n| row(5, text, &n).1);
            rows.map(|r| [r.place, r.before, r.old, r.after, r.new]).collect()
        };
        assert_eq!(rows("Prices rose by 1.5 % in Japan"), [["Slide 5", "Prices rose by ", "1.5", " % in Japan", "1,5"]]);
        assert_eq!(rows("1,234.56"), [["Slide 5", "", "1,234.56", "", "1.234,56"]]);
        assert_eq!(rows("First line\rUp 1.5%\u{b}and more\rLast line"), [["Slide 5", "Up ", "1.5", "% and more", "1,5"]], "only its own paragraph");
        assert_eq!(
            rows("In the first quarter of the year 🚀 the revenue in Japan rose to $1.5bn, which is more than anybody expected before the summer"),
            [["Slide 5", "…year 🚀 the revenue in Japan rose to $", "1.5", "bn, which is more than anybody expected…", "1,5"]]
        );
    }

    #[test]
    fn the_font_with_the_most_letters_is_chosen() {
        let names = ["Aptos", "Calibri", "Georgia"].map(String::from);
        let text = |fonts: &[(&str, i32)]| fonts.iter().map(|(font, letters)| (font.to_string(), *letters)).collect::<BTreeMap<_, _>>();
        let texts = [text(&[("Aptos", 5)]), text(&[("Aptos", 5)]), text(&[("Georgia", 80), ("Aptos", 3)]), text(&[]), text(&[("Not in the list", 900)])];
        assert_eq!(most_used(&names, &texts), (2, vec![3, 0, 1]), "by letters, not by texts");
        assert_eq!(most_used(&names, &[text(&[("Georgia", 5)]), text(&[("Calibri", 5)])]), (1, vec![0, 1, 1]), "the first by name of two");
        assert_eq!(most_used(&names, &[]), (0, vec![0, 0, 0]), "a deck without text");
        let question = font_question(names.to_vec(), &texts, None);
        assert_eq!((question.fields[0].value.as_str(), question.fields[0].counts.as_slice()), ("Georgia", &[3, 0, 1][..]));
        assert_eq!(question.fields[1].value, "Georgia", "nothing is replaced before another font is chosen");
        assert!(font_question(Vec::new(), &[], None).fields[0].value.is_empty());
    }

    #[test]
    fn a_text_in_one_font_is_read_with_few_calls() {
        const TEXTS: &[(&str, i32)] = &[("Count", 3), ("SlideID", 7), ("Type", 17), ("HasTable", 0), ("HasTextFrame", -1), ("Length", 5)];
        const PICTURES: &[(&str, i32)] = &[("Count", 3), ("SlideID", 7), ("Type", 13), ("HasTable", 0), ("HasTextFrame", 0)];
        let read = |numbers, font: &'static [(&str, &str)]| {
            let (calls, texts) = with_fake(None, numbers, |app| {
                fake_says(numbers, font);
                fake_host(app).fonts_by_text().unwrap()
            });
            (calls.len(), times(&calls, "Runs"), texts)
        };
        let (calls, runs, texts) = read(TEXTS, &[("Name", "Aptos")]);
        assert_eq!((texts.len(), runs), (9, 0));
        assert_eq!(texts[0], [("Aptos".to_string(), 5)].into());
        assert_eq!(calls, 9 * 9 + 3 * 4 + 3, "9 for each text with its shape, 4 for each slide, 3 for the deck");
        let (_, runs, texts) = read(TEXTS, &[("Name", "")]);
        assert_eq!((texts.len(), runs), (9, 9 * 4), "a text in several fonts is read run by run");
        const EMPTY: &[(&str, i32)] = &[("Count", 3), ("SlideID", 7), ("Type", 17), ("HasTable", 0), ("HasTextFrame", -1), ("Length", 0)];
        assert!(read(EMPTY, &[("Name", "Aptos")]).2.iter().all(Fonts::is_empty));
        assert!(read(PICTURES, &[]).2.is_empty());
    }

    #[test]
    fn a_sample_is_cut_at_a_word() {
        assert_eq!(first_words("Growth plan", 60), "Growth plan");
        assert_eq!(first_words("Revenue grows in every region but one", 20), "Revenue grows in");
        assert_eq!(first_words("Revenue grows", 7), "Revenue");
        assert_eq!([first_words("🚀🚀🚀🚀", 3), first_words(" 🚀🚀🚀🚀", 3)], ["🚀🚀🚀", " 🚀🚀"], "one long word");
        let sample = |title: &str| font_question(Vec::new(), &[], Some(title.into())).words.remove("sample");
        assert_eq!([sample(" Growth\rplan "), sample(" \r")], [Some("Growth plan".into()), None]);
    }

    #[test]
    fn only_ticked_rows_are_changed() {
        let answer = |value: &str| Answer { id: String::new(), is_other: false, values: [("texts".to_string(), value.to_string())].into() };
        assert_eq!(ticked(&answer("0,2,11"), "texts"), [0, 2, 11]);
        assert!(ticked(&answer(""), "texts").is_empty() && ticked(&answer("1"), "charts").is_empty());
    }

    #[test]
    fn a_chart_lists_every_label_that_changes() {
        let label = |text: &str| CompiledShape { text: Some(text.into()), ..Default::default() };
        let rows = chart_rows(2, "Sales", &[label("Sales"), label("$1.5M"), label("2.0%")], &[label("Sales"), label("$1,5M"), label("2,0%")]);
        assert_eq!(rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(), ["Slide 2, Sales:  $1.5M → $1,5M", "Slide 2, Sales:  2.0% → 2,0%"]);
        assert_eq!([&rows[1].1.place, &rows[1].1.old, &rows[1].1.new], ["Slide 2, Sales", "2.0%", "2,0%"]);
    }

    #[test]
    fn every_language_is_there_once() {
        let mut ids: Vec<i32> = LANGUAGES.iter().map(|l| l.1).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), LANGUAGES.len());
    }

    /// Three slides with three shapes each, all of them charts with a text.
    const CHARTS: &[(&str, i32)] = &[("Count", 3), ("SlideID", 7), ("Type", 17), ("HasTable", 0), ("HasTextFrame", -1), ("HasNotesPage", 0), ("LanguageID", 1031), ("HasChart", -1), ("Length", 7)];
    /// No tag of think-cell's, and then one on every shape.
    const PLAIN: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Text", "Up 1.5%"), ("Name", "Aptos")];
    const THEIRS: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Text", "Up 1.5%"), ("Name", "Aptos"), (THINKCELL_TAG, "x")];

    fn answered(id: &str, values: &[(&str, &str)]) -> Answer {
        Answer { id: id.into(), is_other: false, values: values.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect() }
    }

    /// The question of a tool, then its work after the answer: the calls, the question and what the user is told.
    fn ran(texts: &'static [(&'static str, &'static str)], ask: impl Fn(&MacPowerPointHost) -> Dialog, work: impl Fn(&MacPowerPointHost) -> Result<(), HostError>) -> (Vec<(String, Vec<f64>)>, Dialog, String) {
        NOTES.take();
        let (calls, (dialog, told)) = with_fake(None, CHARTS, |app| {
            fake_says(CHARTS, texts);
            let host = fake_host(app);
            let dialog = ask(&host);
            let told = work(&host).map_or_else(|err| crate::reason(&err), |()| NOTES.take().join(" "));
            (dialog, told)
        });
        (calls, dialog, told)
    }

    /// Every field of the question is in its sentence once, and every word of it is known.
    fn is_a_sentence(dialog: &Dialog) -> bool {
        let keys: Vec<&str> = dialog.ask.split('{').skip(1).map(|part| part.split_once('}').unwrap().0).collect();
        let fields = dialog.fields.iter().filter(|field| !["list", "lines"].contains(&field.kind));
        keys.iter().all(|key| dialog.words.contains_key(key) || fields.clone().any(|field| field.key == *key)) && fields.clone().all(|field| keys.iter().filter(|key| **key == field.key).count() == 1)
    }

    fn kept(dialog: &Dialog) -> Option<&str> {
        assert_eq!(dialog.fields.iter().any(|field| field.key == "theirs"), dialog.words.contains_key("kept"), "the sentence and its tick come together");
        dialog.words.get("kept").map(String::as_str)
    }

    #[test]
    fn a_number_of_think_cell_changes_only_with_the_tick() {
        let all = "0,1,2,3,4,5,6,7,8";
        let run = |texts, values: &[(&str, &str)]| {
            ran(texts, |host| host.decimal_dialog(Some(DecimalMode::DotToComma)).unwrap(), |host| host.switch_deck_decimals(&answered("decimal_comma", values), DecimalMode::DotToComma))
        };
        let (calls, dialog, told) = run(THEIRS, &[]);
        assert_eq!((kept(&dialog), dialog.fields.len()), (Some("9 think-cell charts stay as they are."), 1), "their numbers are not listed");
        assert_eq!((dialog.fields[0].kind, dialog.fields[0].value.as_str(), dialog.fields[0].label), ("check", "false", "Change them too"));
        assert!(is_a_sentence(&dialog) && dialog.text.contains("No other number"), "{}", dialog.text);
        assert_eq!(times(&calls, "Text="), 0);
        assert_eq!(told, "0 The deck is switched to the decimal comma. 9 think-cell charts stay as they are.");
        let (calls, _, told) = run(THEIRS, &[("theirs", "true")]);
        assert_eq!((times(&calls, "Text="), told.as_str()), (9, "1 The deck is switched to the decimal comma. [Undo: undo]"));
        let (calls, dialog, told) = run(PLAIN, &[("texts", all)]);
        assert_eq!((kept(&dialog), dialog.ask), (None, "Switch the whole deck to the decimal **{comma}**"), "without think-cell nothing is new");
        assert_eq!((times(&calls, "Text="), told.as_str()), (9, "1 The deck is switched to the decimal comma. [Undo: undo]"));
    }

    #[test]
    fn the_language_of_think_cell_changes_only_with_the_tick() {
        let run = |texts, values: &[(&str, &str)]| {
            ran(texts, |host| host.language_dialog(), |host| host.set_language(&answered("language", &[&[("language", "Spanish")], values].concat())))
        };
        let (calls, dialog, told) = run(THEIRS, &[]);
        assert_eq!(kept(&dialog), Some("9 think-cell charts stay as they are."));
        assert!(is_a_sentence(&dialog));
        assert_eq!([times(&calls, "LanguageID="), times(&calls, "DefaultLanguageID=")], [0, 1], "what is typed next is Spanish");
        assert_eq!(told, "0 The spelling of the whole deck is now checked as Spanish. 9 think-cell charts stay as they are.");
        let (calls, _, told) = run(THEIRS, &[("theirs", "true")]);
        assert!(times(&calls, "LanguageID=") > 0 && !told.contains("think-cell"), "{told}");
        let (calls, dialog, told) = run(PLAIN, &[]);
        assert_eq!((kept(&dialog), dialog.ask), (None, "Check the spelling of the whole deck as {language}"));
        assert!(times(&calls, "LanguageID=") > 0 && !told.contains("think-cell"), "{told}");
    }

    #[test]
    fn a_font_of_think_cell_is_replaced_only_with_the_tick() {
        let run = |texts, old: &str, values: &[(&str, &str)]| {
            let values = [&[("old", old), ("new", "Georgia")], values].concat();
            ran(texts, |host| host.font_dialog().unwrap(), move |host| host.replace_font(&answered("font", &values)))
        };
        // 9 texts on the slides, and 36 on the three masters with their three layouts: PowerPoint reaches those too.
        let (calls, dialog, told) = run(THEIRS, "Aptos", &[]);
        assert_eq!(kept(&dialog), Some("Text of think-cell that would change too: Aptos in 45 places."));
        assert!(is_a_sentence(&dialog));
        assert_eq!(times(&calls, "Replace"), 0, "PowerPoint replaces a font everywhere at once");
        assert_eq!(told, "The font Aptos is also in text of think-cell, and PowerPoint replaces a font everywhere at once, so nothing was changed. To change that text too, tick “Change them too”.");
        let (calls, _, told) = run(THEIRS, "Aptos", &[("theirs", "true")]);
        assert_eq!((times(&calls, "Replace"), times(&calls, "SeriesCollection"), told.as_str()), (1, 9, "1 “Aptos” is now “Georgia” in the whole deck. [Undo: undo]"));
        let (calls, _, told) = run(THEIRS, "Calibri", &[]);
        assert_eq!((times(&calls, "Replace"), times(&calls, "SeriesCollection")), (1, 0), "their charts are not opened");
        assert_eq!(told, "1 “Calibri” is now “Georgia” in the whole deck. 9 think-cell charts stay as they are. [Undo: undo]");
        let (calls, dialog, told) = run(PLAIN, "Aptos", &[]);
        assert_eq!((kept(&dialog), dialog.ask), (None, "Replace {old} with {new} in the whole deck"));
        assert_eq!((times(&calls, "Replace"), times(&calls, "SeriesCollection"), told.as_str()), (1, 9, "1 “Aptos” is now “Georgia” in the whole deck. [Undo: undo]"));
    }

    #[test]
    fn think_cells_charts_are_counted_in_words() {
        assert_eq!(stay(1), "1 think-cell chart stays as it is.");
        assert_eq!(stay(12), "12 think-cell charts stay as they are.");
        assert_eq!(stay(0), "What think-cell made stays as it is.", "a Gantt chart of theirs is drawn with shapes");
    }

    #[test]
    fn decimal_symbol_leaves_our_references_as_they_are() {
        let run = |texts, mode: DecimalMode, rows: &[(&str, &str)]| {
            ran(texts, |host| host.decimal_dialog(Some(mode)).unwrap(), |host| host.switch_deck_decimals(&answered(dialog_id(mode), rows), mode))
        };
        let all = [("texts", "0,1,2,3,4,5,6,7,8")];
        const PAGE: &[(&str, &str)] = &[("Text", "1. Study. doi:10.1056/x"), ("CC_REFPAGE", "=1. Study. doi:10.1056/x")];
        assert_eq!(times(&run(PAGE, DecimalMode::DotToComma, &all).0, "Text="), 0);
        // In a source line the user's own words still change.
        const LINE: &[(&str, &str)] = &[("Text", "Up 1.5%\rdoi:10.1056/x"), ("CC_REFLIST", "doi:10.1056/x")];
        assert_eq!(times(&run(LINE, DecimalMode::DotToComma, &all).0, "Text="), 9);
        const MARK: &[(&str, &str)] = &[("Text", "54%1,3"), ("CC_CITE", r#"[{"refIds":["a","b"],"lastRendered":"1,3"}]"#)];
        NOTES.take();
        let (calls, _) = with_fake(None, &[], |app| {
            fake_says([CHARTS, &[("Superscript", -1)]].concat().leak(), MARK);
            let host = fake_host(app);
            host.decimal_dialog(Some(DecimalMode::CommaToDot)).unwrap();
            host.switch_deck_decimals(&answered("decimal_point", &all), DecimalMode::CommaToDot).unwrap();
        });
        assert_eq!(times(&calls, "Text="), 0);
    }
}
