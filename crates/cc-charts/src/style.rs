//! The themes a chart can be drawn in. Each one is a small file: the six in `themes/` come with the plugin, others are
//! added by the user. Only the first five values of [`Theme`] are needed, the rest follows from them.

use crate::palette::{
    contrast_ratio, pick_contrast_text_rgb, readable_on, relative_luminance, seen_on, AXIS_LINE_RGB, DEFAULT_SERIES_PALETTE, GRID_LINE_RGB, LEADER_LINE_RGB, TEXT_DARK_RGB,
    TEXT_MUTED_RGB,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::sync::{LazyLock, PoisonError, RwLock};

/// The name of a theme as it is saved in the deck and written in the ribbon: `deep_blue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Look(&'static str);

impl Look {
    pub const HOUSE: Look = Look("house");
    pub const DEEP_BLUE: Look = Look("deep_blue");
    pub const FOREST: Look = Look("forest");
    pub const CRIMSON: Look = Look("crimson");
    pub const GARNET: Look = Look("garnet");
    pub const SLATE: Look = Look("slate");
    /// Those that come with the plugin.
    pub const ALL: [Look; 6] = [Look::HOUSE, Look::DEEP_BLUE, Look::FOREST, Look::CRIMSON, Look::GARNET, Look::SLATE];

    pub fn id(self) -> &'static str {
        self.0
    }

    /// Any name will do. Without a theme of that name it is drawn as House, and keeps the name for when there is one.
    pub fn from_id(id: &str) -> Look {
        if id.is_empty() || id.len() > 128 {
            return Look::HOUSE;
        }
        let mut themes = THEMES.write().unwrap_or_else(PoisonError::into_inner);
        Self::from_id_in(&mut themes, id)
    }

    fn from_id_in(themes: &mut BTreeMap<&'static str, Option<&'static (Theme, Style)>>, id: &str) -> Look {
        if let Some((&known, _)) = themes.get_key_value(id) {
            return Look(known);
        }
        if themes.values().filter(|entry| entry.is_none()).count() >= 256 {
            return Look::HOUSE;
        }
        let id: &'static str = Box::leak(id.into());
        themes.insert(id, None);
        Look(id)
    }

    fn found(self) -> Option<&'static (Theme, Style)> {
        *THEMES.read().unwrap_or_else(PoisonError::into_inner).get(self.0)?
    }

    /// As it was written.
    pub fn theme(self) -> Option<&'static Theme> {
        self.found().map(|(theme, _)| theme)
    }

    pub fn is_known(self) -> bool {
        self.found().is_some()
    }

    pub fn style(self) -> &'static Style {
        self.found().or_else(|| Look::HOUSE.found()).map_or(&BEFORE, |(_, style)| style)
    }

    /// The style for a drawing that stands right on a slide of this color. Where its texts cannot be read, the words
    /// take the color of its own ground, and what goes with them follows.
    pub fn style_on(self, slide_rgb: u32) -> &'static Style {
        let style = self.style();
        let Some((theme, _)) = self.found().or_else(|| Look::HOUSE.found()).filter(|_| !style.reads_on(slide_rgb)) else { return style };
        let ink = [style.ink, style.ground].into_iter().max_by(|a, b| contrast_ratio(*a, slide_rgb).total_cmp(&contrast_ratio(*b, slide_rgb)));
        let mut theme = Theme { ground: Rgb(slide_rgb), ink: Rgb(ink.unwrap_or(style.ink)), soft: None, card: None, ..theme.clone() };
        theme.pattern_colors.iter_mut().flatten().for_each(|rgb| rgb.0 = seen_on(rgb.0, slide_rgb));
        // lean: stays in memory like every theme, one for each color of a slide.
        theme.add().style()
    }
}

impl Default for Look {
    fn default() -> Self {
        Look::HOUSE
    }
}

impl Serialize for Look {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Look {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(|id| Look::from_id(&id))
    }
}

/// `None` for a name that was read somewhere, but has no theme here.
static THEMES: LazyLock<RwLock<BTreeMap<&'static str, Option<&'static (Theme, Style)>>>> = LazyLock::new(|| {
    let files = [
        include_str!("../themes/house.json"),
        include_str!("../themes/deep_blue.json"),
        include_str!("../themes/forest.json"),
        include_str!("../themes/crimson.json"),
        include_str!("../themes/garnet.json"),
        include_str!("../themes/slate.json"),
    ];
    let themes = files.into_iter().filter_map(|file| serde_json::from_str::<Theme>(file).ok());
    RwLock::new(Look::ALL.into_iter().zip(themes).map(|(look, theme)| (look.0, Some(theme.kept()))).collect())
});

/// Written `"#12263F"` in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&format!("#{:06X}", self.0))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let digits = text.trim().trim_start_matches('#');
        let rgb = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == 6);
        rgb.map(Rgb).ok_or_else(|| serde::de::Error::custom(format!("“{text}” is not a color. Colors look like #1A2B3C.")))
    }
}

/// A theme as it is written in its file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    /// The slide behind everything.
    pub ground: Rgb,
    /// Text.
    pub ink: Rgb,
    /// The one thing to look at.
    pub accent: Rgb,
    /// The columns, from the baseline up.
    pub series: Vec<Rgb>,
    /// Text that may be read second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Rgb>,
    /// Everything folded into "Other".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<Rgb>,
    /// Parts of a split waterfall step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<[Rgb; 5]>,
    /// Behind the number of an arrow, and that number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pill: Option<(Rgb, Rgb)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// For what stands out: the title of a chart, the first series, the last year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_strong: Option<String>,
    /// For sums and other large numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_numbers: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_pt: Option<f64>,
    /// The box with the message: its color, its text, its quiet text and its large number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[Rgb; 4]>,
    /// Behind the rows of a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Rgb>,
    /// The slide that opens a chapter: its color, its text and its quiet text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<[Rgb; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Pattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_colors: Option<Vec<Rgb>>,
}

/// The drawing on the slide that opens a chapter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    #[default]
    Dots,
    Bars,
    Arcs,
    Circle,
    Halves,
    Rings,
}

impl Theme {
    /// The name without capitals and signs. The same for two versions of a theme.
    pub fn key(&self) -> String {
        let words = self.name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join("_").to_lowercase()
    }

    /// Another one as soon as a value changes: only what was drawn in the old values can be told from a change by hand.
    pub fn id(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_default();
        // FNV-1a.
        let number = json.bytes().fold(0x811C_9DC5_u32, |number, byte| (number ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        format!("{}_{number:08x}", self.key())
    }

    /// Makes the theme known.
    pub fn add(&self) -> Look {
        self.add_as(&self.id())
    }

    /// The same under the name a deck has for it, which a newer version may have made from more values.
    pub fn add_as(&self, id: &str) -> Look {
        let look = Look::from_id(id);
        // lean: every version of a theme stays in memory, two kilobytes each; let old ones go if somebody changes one all day.
        if !look.is_known() {
            THEMES.write().unwrap_or_else(PoisonError::into_inner).insert(look.0, Some(self.clone().kept()));
        }
        look
    }

    fn kept(self) -> &'static (Theme, Style) {
        let style = self.style();
        Box::leak(Box::new((self, style)))
    }

    fn style(&self) -> Style {
        let or = |given: Option<Rgb>, usual: u32| given.map_or(usual, |rgb| rgb.0);
        let ground = self.ground.0;
        let reads = |text: u32, on: u32| contrast_ratio(text, on) >= 4.5;
        let is_dark = reads(0xFFFFFF, ground);
        let first_ink = readable_on(self.ink.0, ground);
        // The same texts stand on the slide and on a card.
        let on_both = |rgb: u32, card: u32| Some(readable_on(readable_on(rgb, ground), card)).filter(|text| reads(*text, ground) && reads(*text, card));
        let usual = if ground == 0xFFFFFF || is_dark { mix(ground, first_ink, 5) } else { 0xFFFFFF };
        let away_from_ink = if relative_luminance(first_ink) > relative_luminance(ground) { 0x000000 } else { 0xFFFFFF };
        let mut cards = self.card.map(|card| card.0).into_iter().chain([usual]);
        let card = cards.find(|card| on_both(self.ink.0, *card).is_some()).unwrap_or(mix(ground, away_from_ink, 5));
        let ink = on_both(self.ink.0, card).unwrap_or(first_ink);
        let readable = |rgb: u32| on_both(rgb, card).unwrap_or(ink);
        let accent = readable(self.accent.0);
        let mut series: Vec<u32> = self.series.iter().map(|rgb| rgb.0).collect();
        if series.is_empty() {
            series.push(accent);
        }
        for i in 0..8usize.saturating_sub(series.len()) {
            // The first ones once more, paler or darker, so that no two neighbors look alike.
            let tones = [mix(series[i], ground, 55), mix(series[i], ink, 45), mix(ground, ink, 40)];
            let last = series[series.len() - 1];
            series.push(tones.into_iter().find(|tone| contrast_ratio(*tone, last) >= NEIGHBORS).unwrap_or(ink));
        }
        let (total, gain) = (or(self.total, series[0]), or(self.gain, series[1]));
        let red = if is_dark { 0xF58AA0 } else { 0xC23B2E };
        let apart = |a: u32, b: u32| [16, 8, 0].iter().map(|shift| (a >> shift & 0xFF).abs_diff(b >> shift & 0xFF)).sum::<u32>();
        // Red for a loss, unless red is what this theme uses for a gain or a total.
        let loss = or(self.loss, if apart(red, gain) > 150 && apart(red, total) > 150 { red } else { mix(ground, ink, 45) });
        let split = self.split.map(|split| split.map(|rgb| rgb.0)).unwrap_or_else(|| {
            let mut free = series.iter().copied().filter(|rgb| ![gain, loss, total].contains(rgb));
            std::array::from_fn(|i| free.next().unwrap_or_else(|| mix(ground, ink, 20 + 12 * i as u32)))
        });
        let font = self.font.clone().unwrap_or_else(|| "Aptos".into());
        let font_strong = self.font_strong.clone().unwrap_or_else(|| font.clone());
        // Texts on a fill, whoever chose them, can be read on it.
        let tile = self.tile.map(|t| t.map(|rgb| rgb.0)).unwrap_or_else(|| {
            let text = pick_contrast_text_rgb(series[0]);
            [series[0], text, mix(text, series[0], 25), accent]
        });
        let tile = [tile[0], readable_on(tile[1], tile[0]), readable_on(tile[2], tile[0]), readable_on(tile[3], tile[0])];
        let section = self.section.map(|s| s.map(|rgb| rgb.0)).unwrap_or([tile[0], tile[1], tile[2]]);
        let section = [section[0], readable_on(section[1], section[0]), readable_on(section[2], section[0])];
        let pattern_colors: Vec<u32> = self.pattern_colors.iter().flatten().map(|rgb| rgb.0).collect();
        let pill = self.pill.map_or((accent, pick_contrast_text_rgb(accent)), |(fill, text)| (fill.0, text.0));
        let soft = readable(or(self.soft, mix(ink, ground, 35)));
        Style {
            name: self.name.clone(),
            split,
            gain,
            loss,
            total,
            accent,
            other: or(self.other, mix(ground, ink, 18)),
            font_title: self.font_title.clone().unwrap_or_else(|| font_strong.clone()),
            title_pt: self.title_pt.unwrap_or(30.0).clamp(18.0, 44.0),
            tile,
            card,
            section,
            pattern: self.pattern.unwrap_or_default(),
            pattern_colors: if pattern_colors.is_empty() { vec![tile[3], mix(section[0], section[1], 18)] } else { pattern_colors },
            font_strong,
            font_numbers: self.font_numbers.clone().unwrap_or_else(|| font.clone()),
            font,
            ground,
            ink,
            soft,
            mark: soft,
            thin: soft,
            axis: mix(ground, ink, 25),
            grid: mix(ground, ink, 10),
            areas: [(ink, 8), (ink, 3), (ink, 6), (accent, 18), (ink, 5), (accent, 14), (ink, 2), (ink, 5)].map(|(rgb, pct)| mix(ground, rgb, pct)),
            pill: (pill.0, readable_on(pill.1, pill.0)),
            gap_pct: (37, 60),
            series,
        }
    }
}

/// How much two neighbors in a column differ in brightness at least.
const NEIGHBORS: f64 = 1.35;

/// `pct` percent of `b` in `a`.
pub fn mix(a: u32, b: u32, pct: u32) -> u32 {
    let pct = pct.min(100);
    let part = |shift: u32| (((a >> shift & 0xFF) * (100 - pct) + (b >> shift & 0xFF) * pct + 50) / 100) << shift;
    part(16) | part(8) | part(0)
}

/// Everything a drawing needs to know about its theme.
#[derive(Debug, PartialEq)]
pub struct Style {
    pub name: String,
    pub series: Vec<u32>,
    /// Apart from the colors for gain, loss and total.
    pub split: [u32; 5],
    pub gain: u32,
    pub loss: u32,
    pub total: u32,
    /// Also for milestones in a plan. Can be read as text on the ground.
    pub accent: u32,
    pub other: u32,
    pub font: String,
    pub font_strong: String,
    pub font_numbers: String,
    pub font_title: String,
    pub title_pt: f64,
    pub tile: [u32; 4],
    pub card: u32,
    pub section: [u32; 3],
    pub pattern: Pattern,
    pub pattern_colors: Vec<u32>,
    pub ground: u32,
    pub ink: u32,
    pub soft: u32,
    /// Arrows and brackets.
    pub mark: u32,
    /// Lines that lead from one thing to another.
    pub thin: u32,
    pub axis: u32,
    pub grid: u32,
    /// Quiet areas: the head of a plan, every other row, weekends, a marked time, and the four quadrants.
    pub areas: [u32; 8],
    pub pill: (u32, u32),
    /// Space between columns, in percent of their width: stacked ones, others.
    pub gap_pct: (u16, u16),
}

impl Style {
    /// Whether its texts can be read on a slide of this color.
    pub fn reads_on(&self, slide_rgb: u32) -> bool {
        [self.ink, self.soft].iter().all(|text| contrast_ratio(*text, slide_rgb) >= 4.5)
    }
}

/// How charts were drawn before there were themes. Those of older decks still are.
pub(crate) static BEFORE: LazyLock<Style> = LazyLock::new(|| Style {
    name: String::new(),
    series: DEFAULT_SERIES_PALETTE.to_vec(),
    // Navy, teal and crimson already mean total, gain and loss in a waterfall.
    split: [0x2E75B6, 0xD97706, 0x15803D, 0x475569, 0x94A3B8],
    gain: 0x00A896,
    loss: 0xDC2626,
    total: 0x1B365D,
    accent: 0xD97706,
    other: 0x94A3B8,
    font: "Calibri".into(),
    font_strong: "Calibri".into(),
    font_numbers: "Calibri".into(),
    // Slide parts came with the themes, so none was ever drawn like this.
    font_title: "Calibri".into(),
    title_pt: 30.0,
    tile: [0x1B365D, 0xFFFFFF, 0xFFFFFF, 0xFFFFFF],
    card: 0xF8FAFC,
    section: [0x1B365D, 0xFFFFFF, 0xFFFFFF],
    pattern: Pattern::Dots,
    pattern_colors: vec![0x00A896],
    ground: 0xFFFFFF,
    ink: TEXT_DARK_RGB,
    soft: TEXT_MUTED_RGB,
    mark: TEXT_DARK_RGB,
    thin: LEADER_LINE_RGB,
    axis: AXIS_LINE_RGB,
    grid: GRID_LINE_RGB,
    areas: [0xE8EDF4, 0xF8FAFC, 0xEEF2F7, 0xFDEFD5, 0xEEF3FA, 0xE3F4F1, 0xF5F5F6, 0xFDF5E9],
    pill: (0xFFFFFF, TEXT_DARK_RGB),
    gap_pct: (65, 100),
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::contrast_ratio;
    use crate::sequence::tests::ALL_KINDS;
    use crate::sequence::*;
    use cc_ooxml::persistence::RectPtBaseline;

    fn theme(json: &str) -> Theme {
        serde_json::from_str(json).unwrap()
    }

    /// Those that come with the plugin, and two a user might write: the shortest one possible, and a hard one.
    fn all_looks() -> Vec<Look> {
        let own = [
            r##"{"name":"Short One","ground":"#FFFFFF","ink":"#222222","accent":"#FFD400","series":["#FFD400"]}"##,
            r##"{"name":"Red Night","ground":"#1A0A0A","ink":"#553333","accent":"#5A1010","series":["#FF3B30","#D92B2B","#C02020"]}"##,
        ];
        Look::ALL.into_iter().chain(own.map(|json| theme(json).add())).collect()
    }

    fn chart(kind: SequenceChartKind, look: Look) -> SequenceChartModel {
        let mut m = SequenceChartModel::new("c", kind, RectPtBaseline { left: 40.0, top: 100.0, width: 440.0, height: 300.0 });
        m.start_in(look);
        m
    }

    fn drawn(m: &SequenceChartModel) -> CompiledSequenceChart {
        compile_sequence_chart(m, &extract_series_from_datasheet(&starter_datasheet("s", m.kind)), None)
    }

    fn roles(c: &CompiledSequenceChart, role: &str) -> usize {
        c.fallback_geometry_shapes.iter().chain(&c.overlay_shapes).filter(|s| s.role == role).count()
    }

    #[test]
    fn neighbors_differ_in_brightness_so_everybody_can_tell_them_apart() {
        for look in Look::ALL {
            let s = look.style();
            for colors in [s.series.as_slice(), &s.split] {
                for pair in colors.windows(2) {
                    let ratio = contrast_ratio(pair[0], pair[1]);
                    assert!(ratio >= NEIGHBORS, "{}: {:06X} and {:06X} differ by {ratio:.2}", s.name, pair[0], pair[1]);
                }
            }
        }
        for look in all_looks() {
            let s = look.style();
            assert!(s.series.len() >= 8);
            for part in s.split {
                assert!(![s.gain, s.loss, s.total].contains(&part), "{}: {part:06X} means something else in a waterfall", s.name);
            }
            assert!(s.gain != s.loss && s.loss != s.total, "{}", s.name);
            let on = |fill: u32, texts: &[u32]| texts.iter().for_each(|t| assert!(contrast_ratio(fill, *t) >= 4.4, "{}: {t:06X} on {fill:06X}", s.name));
            on(s.tile[0], &s.tile[1..]);
            on(s.section[0], &s.section[1..]);
            on(s.card, &[s.ink, s.soft, s.accent]);
            on(s.ground, &[s.ink, s.soft, s.accent]);
            on(s.pill.0, &[s.pill.1]);
            assert!(!s.pattern_colors.is_empty());
        }
    }

    #[test]
    fn texts_can_be_read_on_the_slide_and_on_a_card_whatever_colors_somebody_picks() {
        let steps = [0x00, 0x33, 0x66, 0x99, 0xCC, 0xFF];
        let mut grounds: Vec<u32> = steps.iter().flat_map(|r| steps.iter().flat_map(move |g| steps.map(|b| r << 16 | g << 8 | b))).collect();
        // Around here black and white can both be read, or nearly so.
        grounds.extend((0x60..0x90).map(|v| v << 16 | v << 8 | v));
        grounds.extend([0x0078D4, 0x00857C, 0xD04A02, 0x727680]);
        let bare = theme(r##"{"name":"Any","ground":"#FFFFFF","ink":"#111111","accent":"#FFD400","series":["#0B7F70"]}"##);
        for (ground, ink) in grounds.into_iter().flat_map(|ground| [0xFFFFFF, 0x000000, 0x777777].map(|ink| (ground, ink))) {
            for card in [None, Some(0xFFFFFF), Some(0x000000), Some(0xA21F0E), Some(0x767676)] {
                let s = Theme { ground: Rgb(ground), ink: Rgb(ink), card: card.map(Rgb), ..bare.clone() }.style();
                for (on, text) in [s.ground, s.card].into_iter().flat_map(|on| [s.ink, s.soft, s.accent].map(|text| (on, text))) {
                    let ratio = contrast_ratio(on, text);
                    assert!(ratio >= 4.5, "ground {ground:06X}, ink {ink:06X}, card {card:06X?}: {text:06X} on {on:06X} has {ratio:.2}");
                }
            }
        }
        let on_blue = Theme { ground: Rgb(0x0078D4), ink: Rgb(0xFFFFFF), ..bare.clone() }.style();
        assert_eq!(on_blue.ink, 0xFFFFFF, "white on this blue is fine as it was written");
        assert_ne!(on_blue.card, on_blue.ground, "a card can still be seen");
        assert_eq!(Theme { card: Some(Rgb(0xF0E8D8)), ..bare }.style().card, 0xF0E8D8, "one that fits is taken as it is");
    }

    #[test]
    fn every_text_of_every_chart_can_be_read_in_every_theme() {
        for (look, kind) in all_looks().into_iter().flat_map(|l| ALL_KINDS.map(|k| (l, k))) {
            let c = drawn(&chart(kind, look));
            let areas: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.fill_rgb.is_some()).collect();
            for text in c.overlay_shapes.iter().filter(|s| s.text.as_ref().is_some_and(|t| !t.is_empty())) {
                let b = text.bounds_pt;
                let mid = (b.left + b.width / 2.0, b.top + b.height / 2.0);
                let is_under = |b: RectPtBaseline| b.left < mid.0 && mid.0 < b.left + b.width && b.top < mid.1 && mid.1 < b.top + b.height;
                // Bands and slices are no boxes: what lies under their numbers is checked elsewhere.
                if areas.iter().any(|a| !a.points.is_empty() || a.arc.is_some() || !a.rings.is_empty()) {
                    continue;
                }
                let ground = text.fill_rgb.or_else(|| areas.iter().rev().find(|a| is_under(a.bounds_pt))?.fill_rgb).unwrap_or(look.style().ground);
                let ratio = contrast_ratio(text.text_rgb.unwrap(), ground);
                // On a color that is neither light nor dark, no number reaches more.
                let least = if Look::ALL.contains(&look) { 4.4 } else { 3.9 };
                assert!(ratio >= least, "{look:?} {kind:?}: {:?} ({}) on {ground:06X} has {ratio:.1}", text.text, text.role);
            }
        }
    }

    #[test]
    fn a_style_gets_light_words_on_a_dark_slide_and_dark_ones_on_a_light_slide() {
        for look in Look::ALL {
            let own = look.style();
            assert_eq!(look.style_on(own.ground), own, "on its own ground");
            for slide in [0x000000, 0x12263F, 0x3A0A1B, 0x5A6B7C, 0x808080, 0xC8102E, 0xCCCCCC, 0xF6F8FB, 0xFFFFFF] {
                let style = look.style_on(slide);
                for text in [style.ink, style.soft] {
                    assert!(contrast_ratio(text, slide) >= 4.5, "{look:?} {text:06X} on {slide:06X}");
                }
                assert!(contrast_ratio(style.ink, style.card) >= 4.5, "{look:?} on a card on {slide:06X}");
                assert_eq!((&style.series, &style.font), (&own.series, &own.font));
            }
        }
        let is_light = |rgb: u32| relative_luminance(rgb) > 0.5;
        assert!(is_light(Look::HOUSE.style_on(0x12263F).ink) && !is_light(Look::SLATE.style_on(0xFFFFFF).ink));
        assert_eq!(Look::HOUSE.style_on(0xFFFFFF), Look::HOUSE.style(), "it can be read there as it is");
    }

    #[test]
    fn five_values_are_enough_for_a_theme_and_what_is_given_is_kept() {
        let bare = theme(r##"{"name":"My Bank 2027!","ground":"#FFFFFF","ink":"#101010","accent":"#FFD400","series":["#003366","#FFD400"]}"##);
        assert_eq!(bare.key(), "my_bank_2027");
        let s = bare.style();
        assert_eq!((&s.series[..2], s.total, s.gain), (&[0x003366, 0xFFD400][..], 0x003366, 0xFFD400));
        assert!(contrast_ratio(s.accent, s.ground) >= 4.5, "yellow text would not be readable");
        assert_eq!((s.title_pt, s.pattern, s.tile[0], s.section[0]), (30.0, Pattern::Dots, 0x003366, 0x003366));
        assert_eq!((s.font_strong.as_str(), s.font_numbers.as_str()), (s.font.as_str(), s.font.as_str()));
        let known = theme(include_str!("../themes/garnet.json"));
        let s = known.style();
        assert_eq!((s.gain, s.loss, s.split[4], s.pill.0, s.font_numbers.as_str()), (0xF09A70, 0x93827B, 0x3F5C62, 0x6E1030, "Bell MT"));
        assert_eq!((s.font_title.as_str(), s.title_pt, s.tile[3], s.pattern), ("Bell MT", 36.0, 0x6E1030, Pattern::Halves));
let keys = |v: serde_json::Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        let written = serde_json::to_value(&known).unwrap();
        assert_eq!(serde_json::from_value::<Theme>(written.clone()).unwrap(), known);
        assert_eq!(keys(written), keys(serde_json::from_str(include_str!("../themes/garnet.json")).unwrap()), "nothing is lost");
    }

    #[test]
    fn a_color_is_written_as_people_write_it() {
        let read = |json: &str| serde_json::from_str::<Rgb>(json);
        assert_eq!((read("\"#12263F\"").unwrap(), read("\"12263f\"").unwrap()), (Rgb(0x12263F), Rgb(0x12263F)));
        assert_eq!(serde_json::to_string(&Rgb(0xE9C8A)).unwrap(), "\"#0E9C8A\"");
        for wrong in ["\"red\"", "\"#FFF\"", "\"#12345G\"", "7"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_color_picked_by_hand_survives_a_change_of_look_and_holds_no_other() {
        let mut m = chart(SequenceChartKind::StackedColumn, Look::DEEP_BLUE);
        m.set_part_color(2, 0x123456);
        m.look = Some(Look::CRIMSON);
        let colors = &Look::CRIMSON.style().series;
        assert_eq!([0, 1, 2, 3].map(|p| m.part_color(p)), [colors[0], colors[1], 0x123456, colors[3]]);
    }

    #[test]
    fn a_chart_without_axis_gets_one_when_its_numbers_are_off() {
        let mut m = chart(SequenceChartKind::ClusteredColumn, Look::DEEP_BLUE);
        assert_eq!((roles(&drawn(&m), "chart_axis_tick"), roles(&drawn(&m), "chart_fb_grid")), (0, 0));
        m.label_content = LabelContentMode::None;
        assert!(roles(&drawn(&m), "chart_axis_tick") > 2);
    }

    #[test]
    fn a_column_is_round_where_it_ends_and_nowhere_else() {
        use SequenceChartKind::*;
        let data = |kind, below: bool| {
            let mut data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            data.series.iter_mut().filter(|_| below).flat_map(|s| &mut s.values).for_each(|v| *v = -*v);
            data
        };
        for (kind, below) in [StackedColumn, StackedBar, ClusteredColumn, ClusteredBar, Combo].into_iter().flat_map(|k| [(k, false), (k, true)]) {
            let c = compile_sequence_chart(&chart(kind, Look::HOUSE), &data(kind, below), None);
            let bars: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_fb_bar").collect();
            let far = |b: &CompiledShape| {
                let r = b.bounds_pt;
                match (kind.is_horizontal(), below) {
                    (false, false) => -r.top,
                    (false, true) => r.top + r.height,
                    (true, false) => r.left + r.width,
                    (true, true) => -r.left,
                }
            };
            for bar in &bars {
                let r = bar.bounds_pt;
                let same_column = |o: &&&CompiledShape| if kind.is_horizontal() { o.bounds_pt.top == r.top } else { o.bounds_pt.left == r.left };
                let is_last = bars.iter().filter(same_column).all(|o| far(o) <= far(bar));
                assert_eq!(bar.points.len() > 4, is_last, "{kind:?} below {below}: {}", bar.cc_shape_id);
                // The two corners at the end are cut off, those at the foot are not.
                let is_there = |x: f64, y: f64| bar.points.iter().any(|p| (p.0 - x).hypot(p.1 - y) < 0.01);
                let corners = [(r.left, r.top), (r.left + r.width, r.top), (r.left, r.top + r.height), (r.left + r.width, r.top + r.height)];
                let kept = corners.map(|(x, y)| is_there(x, y));
                let want = match (kind.is_horizontal(), below) {
                    (false, false) => [false, false, true, true],
                    (false, true) => [true, true, false, false],
                    (true, false) => [true, false, true, false],
                    (true, true) => [false, true, false, true],
                };
                assert!(!is_last || kept == want, "{kind:?} below {below}: {kept:?}");
            }
        }
        assert!(drawn(&chart(MekkoAbsolute, Look::HOUSE)).fallback_geometry_shapes.iter().all(|s| s.points.is_empty()), "its columns touch");
    }

    #[test]
    fn growth_is_a_line_that_rises_with_the_columns_and_crosses_no_number() {
        use SequenceChartKind::*;
        let sheets: [(&str, fn(usize, f64) -> f64); 5] = [
            ("as it is", |_, v| v),
            ("falling", |c, v| v / (1.0 + c as f64)),
            ("a peak", |c, v| if c == 1 { v * 2.5 } else { v }),
            ("a dip", |c, v| if c == 1 { v * 0.2 } else { v }),
            ("flat", |_, _| 100.0),
        ];
        for (kind, (name, change)) in [StackedColumn, Stacked100Column, ClusteredColumn, Line, Combo, Area].into_iter().flat_map(|k| sheets.map(|s| (k, s))) {
            let mut data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            data.series.iter_mut().for_each(|s| s.values.iter_mut().enumerate().for_each(|(c, v)| *v = change(c, *v)));
            let mut m = chart(kind, Look::FOREST);
            let map = compile_sequence_chart(&m, &data, None).map;
            crate::decorations::add(&mut m, &map, "cagr", None).unwrap();
            let c = compile_sequence_chart(&m, &data, None);
            let lines: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_deco_line" && s.line_endpoints.is_some()).collect();
            let [line] = lines[..] else { panic!("{kind:?} {name}: {} lines", lines.len()) };
            let (x1, y1, x2, y2) = line.line_endpoints.unwrap();
            if name == "as it is" && kind == StackedColumn {
                assert!(y2 < y1 - 20.0, "{kind:?}: does not rise");
            }
            assert_eq!(roles(&c, "chart_deco_dot"), 2);
            let pill = c.overlay_shapes.iter().find(|s| s.role == "chart_deco_label").unwrap();
            assert_eq!((pill.kind, pill.fill_rgb), (CompiledShapeKind::Pill, Some(Look::FOREST.style().pill.0)));
            for text in c.overlay_shapes.iter().filter(|s| s.role != "chart_deco_label" && s.text.as_ref().is_some_and(|t| !t.is_empty())) {
                let (l, t, r, b) = crate::sequence::text_rect(text);
                let is_hit = (0..=200).map(|i| f64::from(i) / 200.0).any(|f| {
                    let (x, y) = (x1 + (x2 - x1) * f, y1 + (y2 - y1) * f);
                    l < x && x < r && t < y && y < b
                });
                let p = pill.bounds_pt;
                let is_covered = l < p.left + p.width && p.left < r && t + 1.0 < p.top + p.height && p.top + 1.0 < b;
                assert!(!is_hit && !is_covered, "{kind:?} {name}: {:?} ({}) hit by the line: {is_hit}, by its number: {is_covered}", text.text, text.role);
            }
            assert!(y1.min(y2) > m.bounds_pt.top + 28.0, "{kind:?} {name}: runs into the title");
        }
    }

    #[test]
    fn a_chart_on_its_side_says_growth_like_one_that_stands() {
        for (kind, look, said) in [
            (SequenceChartKind::StackedBar, Some(Look::HOUSE), "+25% a year"),
            (SequenceChartKind::StackedColumn, Some(Look::HOUSE), "+25% a year"),
            (SequenceChartKind::StackedBar, None, "CAGR +24.7%"),
        ] {
            let data = extract_series_from_datasheet(&starter_datasheet("s", kind));
            let mut m = SequenceChartModel { look, ..chart(kind, Look::HOUSE) };
            let map = compile_sequence_chart(&m, &data, None).map;
            crate::decorations::add(&mut m, &map, "cagr", None).unwrap();
            let c = compile_sequence_chart(&m, &data, None);
            assert_eq!(c.overlay_shapes.iter().find(|s| s.role == "chart_deco_label").unwrap().text.as_deref(), Some(said), "{kind:?}");
        }
    }

    #[test]
    fn growth_is_said_in_plain_words() {
        use crate::decorations::growth_text;
        let years = |to: f64| growth_text(100.0, to, 2.0, true, false);
        assert_eq!((years(156.25).as_str(), years(106.09).as_str(), years(64.0).as_str()), ("+25% a year", "+3.0% a year", "-20% a year"));
        assert_eq!(growth_text(100.0, 106.09, 2.0, true, true), "+3,0% a year");
        assert_eq!(growth_text(100.0, 156.25, 2.0, false, false), "CAGR +25%", "columns that are no years");
        assert_eq!(growth_text(-5.0, 10.0, 2.0, true, false), "n/a");
    }

    #[test]
    fn the_unit_stands_once_in_the_title_and_not_on_every_number() {
        let m = chart(SequenceChartKind::StackedColumn, Look::FOREST);
        assert_eq!((m.title.as_str(), m.format_value(290.0).as_str()), ("Stacked Column, $M", "290"));
        let shares = chart(SequenceChartKind::Stacked100Column, Look::FOREST);
        assert_eq!(shares.format_value(29.0), "29%", "a share keeps its sign");
        for kind in [SequenceChartKind::Gantt, SequenceChartKind::Pie, SequenceChartKind::Scatter, SequenceChartKind::Line] {
            assert_eq!(chart(kind, Look::FOREST).title, kind.display_name(), "shows no amount in $M");
        }
    }

    #[test]
    fn numbers_on_a_part_can_be_read() {
        use SequenceChartKind::*;
        for (look, kind) in Look::ALL.into_iter().flat_map(|l| [StackedColumn, StackedBar, Stacked100Column, Waterfall, WaterfallBar].map(|k| (l, k))) {
            let c = drawn(&chart(kind, look));
            for label in c.overlay_shapes.iter().filter(|s| s.role == "chart_seg_label" && s.fill_rgb.is_none()) {
                let mid = (label.bounds_pt.left + label.bounds_pt.width / 2.0, label.bounds_pt.top + label.bounds_pt.height / 2.0);
                let is_under = |b: RectPtBaseline| b.left < mid.0 && mid.0 < b.left + b.width && b.top < mid.1 && mid.1 < b.top + b.height;
                let ground = c.fallback_geometry_shapes.iter().find(|s| s.role == "chart_fb_bar" && is_under(s.bounds_pt)).and_then(|s| s.fill_rgb).unwrap_or(look.style().ground);
                let ratio = contrast_ratio(label.text_rgb.unwrap(), ground);
                assert!(ratio >= 4.5, "{look:?} {kind:?}: {:?} on {ground:06X} has {ratio:.1}", label.text);
            }
        }
    }

    #[test]
    fn the_key_shows_the_very_color_of_its_series() {
        for look in Look::ALL {
            let m = chart(SequenceChartKind::StackedBar, look);
            let c = drawn(&m);
            let keys: Vec<_> = c.fallback_geometry_shapes.iter().filter(|s| s.role == "chart_series_key").map(|s| s.fill_rgb.unwrap()).collect();
            assert_eq!(keys, [0, 1, 2, 3].map(|p| m.part_color(p)), "{look:?}");
        }
    }

    #[test]
    fn the_usual_font_and_gap_can_be_chosen_on_purpose() {
        let mut m = chart(SequenceChartKind::StackedColumn, Look::DEEP_BLUE);
        assert_eq!((m.font(), m.gap_pct()), ("Aptos", 37), "those of the look");
        (m.font_name, m.gap_width_pct) = ("Calibri".into(), 65);
        assert_eq!((m.font(), m.gap_pct()), ("Calibri", 65));
        m.change_look(Look::CRIMSON);
        assert_eq!((m.font(), m.gap_pct()), ("Calibri", 65), "and stay");
    }

    #[test]
    fn a_chart_from_before_the_looks_takes_one_and_keeps_only_what_was_picked() {
        let bounds = RectPtBaseline { left: 40.0, top: 100.0, width: 440.0, height: 300.0 };
        let mut m = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, bounds);
        m.set_part_color(2, 0x123456);
        let title = m.title.clone();
        m.change_look(Look::CRIMSON);
        let s = Look::CRIMSON.style();
        assert_eq!([0, 1, 2].map(|p| m.part_color(p)), [s.series[0], s.series[1], 0x123456]);
        assert_eq!((m.font(), m.gap_pct(), m.title.as_str(), m.prefix.as_str()), (s.font.as_str(), s.gap_pct.0, title.as_str(), "$"));
        assert!(m.label_pt.is_some(), "readable text comes with the look");
    }

    #[test]
    fn the_six_themes_are_there_under_their_names() {
        for look in Look::ALL {
            assert!(look.is_known() && Look::from_id(look.id()) == look, "{look:?}");
            assert_eq!(look.style().name.to_lowercase().replace(' ', "_"), look.id());
        }
        assert_eq!(Look::from_id(""), Look::HOUSE);
    }

    #[test]
    fn a_theme_that_is_not_here_is_drawn_as_house_and_keeps_its_name() {
        let look: Look = serde_json::from_str("\"colleague\"").unwrap();
        assert_eq!((look.style(), look.is_known()), (Look::HOUSE.style(), false));
        assert_eq!(serde_json::to_string(&look).unwrap(), "\"colleague\"");
        let theme = theme(r##"{"name":"Colleague","ground":"#FFFFFF","ink":"#111111","accent":"#7A3EF0","series":["#7A3EF0"]}"##);
        let look = Look::from_id(&theme.id());
        assert_eq!((look.is_known(), look.theme()), (false, None));
        assert_eq!(theme.add(), look);
        assert_eq!((look.style().name.as_str(), look.theme()), ("Colleague", Some(&theme)), "as soon as the theme is there");
    }

    #[test]
    fn a_changed_theme_is_a_new_one_and_decks_drawn_in_the_old_one_keep_it() {
        let old = theme(r##"{"name":"My Bank","ground":"#FFFFFF","ink":"#111111","accent":"#7A3EF0","series":["#7A3EF0"]}"##);
        assert_eq!(old.id(), "my_bank_f335eee6", "decks hold this name, so it must never come out differently");
        let new = Theme { accent: Rgb(0x0B7F70), ..old.clone() };
        assert_eq!(new.key(), old.key());
        let (was, now) = (old.add(), new.add());
        assert_eq!((was.theme(), now.theme()), (Some(&old), Some(&new)));
        assert_ne!(was.style().accent, now.style().accent);
    }

    #[test]
    fn a_word_that_means_nothing_is_refused() {
        let read = |word: &str| serde_json::from_str::<Theme>(&format!(r##"{{"name":"A","ground":"#FFFFFF","ink":"#111111","accent":"#7A3EF0","series":[],"{word}":"#7A3EF0"}}"##));
        assert!(read("gain").is_ok());
        assert!(read("gian").unwrap_err().to_string().starts_with("unknown field `gian`"));
    }

    #[test]
    fn a_gap_set_by_hand_stays() {
        let mut m = chart(SequenceChartKind::StackedColumn, Look::DEEP_BLUE);
        let width = |m: &SequenceChartModel| drawn(m).fallback_geometry_shapes.iter().find(|s| s.role == "chart_fb_bar").unwrap().bounds_pt.width;
        let narrow = width(&m);
        m.gap_width_pct = 150;
        assert!(width(&m) < narrow * 0.7);
    }

    #[test]
    fn mix_clamps_pct_and_from_id_guards_untrusted_ids() {
        assert_eq!(mix(0x112233, 0xAABBCC, 150), 0xAABBCC);
        assert_eq!(mix(0x112233, 0xAABBCC, u32::MAX), 0xAABBCC);

        let too_long = "x".repeat(129);
        assert_eq!(Look::from_id(&too_long), Look::HOUSE);

        let mut map = BTreeMap::new();
        for i in 0..256 {
            let id = format!("unknown_theme_{i}");
            assert_eq!(Look::from_id_in(&mut map, &id).id(), id);
        }
        assert_eq!(Look::from_id_in(&mut map, "unknown_theme_256"), Look::HOUSE);
    }
}
