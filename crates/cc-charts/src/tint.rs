//! A color of the deck, and how much of it: the rest is the color of the slide.

use crate::palette::{contrast_ratio, srgb_to_linear};
use crate::style::mix;
use serde::{Deserialize, Serialize};

/// The six accents, Text 1 and Text 2, as PowerPoint numbers them (`MsoThemeColorIndex`).
pub const SLOTS: [u8; 8] = [5, 6, 7, 8, 9, 10, 13, 15];
/// Stands beside [`SLOTS`] for the color a part of a chart has by itself. It is none of PowerPoint's.
pub const OWN: u8 = 0;
/// No other tint can be made, so that a deck keeps to a few.
pub const STEPS: [u8; 5] = [100, 80, 60, 40, 20];
/// A smaller distance (CIEDE2000) and two colors side by side are taken for one.
const ALIKE: f64 = 5.0;
/// Less contrast with the slide, and a part is hardly seen on it.
const FAINT: f64 = 1.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tint {
    pub slot: u8,
    pub pct: u8,
}

/// One color of the row: its number in PowerPoint, how it looks now, what VoiceOver calls it, and the fields of its strip.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeckColor {
    pub slot: u8,
    pub rgb: u32,
    pub name: String,
    /// In the order of [`STEPS`].
    pub steps: [u32; 5],
}

/// The colors to choose from. Two that are equal are one, the first.
pub fn deck_colors(theme: &[(u8, u32)], ground: u32) -> Vec<DeckColor> {
    let mut colors: Vec<DeckColor> = Vec::new();
    for &(slot, rgb) in theme {
        if !colors.iter().any(|c| c.rgb == rgb) {
            let name = format!("Color {}, {}", colors.len() + 1, color_name(rgb));
            colors.push(DeckColor { slot, rgb, name, steps: STEPS.map(|pct| tinted(rgb, pct, ground)) });
        }
    }
    colors
}

/// The color mixed with the slide, so that 20 % steps back on a dark one too. It is not see-through.
pub fn tinted(rgb: u32, pct: u8, ground: u32) -> u32 {
    mix(ground, rgb, pct.min(100).into())
}

/// The one among the others that a reader would take this color for, by its name.
pub fn looks_like(rgb: u32, others: &[(String, u32)]) -> Option<&str> {
    let near = others.iter().map(|(name, other)| (name, apart(lab(rgb), lab(*other)))).filter(|(_, distance)| *distance < ALIKE);
    near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(name, _)| name.as_str())
}

pub fn is_hard_to_see(rgb: u32, ground: u32) -> bool {
    contrast_ratio(rgb, ground) < FAINT
}

fn channels(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from(rgb >> shift & 0xFF))
}

fn color_name(rgb: u32) -> String {
    let [r, g, b] = channels(rgb).map(|v| v / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max < 0.12 {
        return "black".into();
    }
    if max - min < 0.08 {
        return if min > 0.93 { "white" } else { "grey" }.into();
    }
    let hue = match ((3f64.sqrt() * (g - b)).atan2(2.0 * r - g - b).to_degrees().rem_euclid(360.0), max) {
        (12.0..45.0, ..0.62) => "brown",
        (12.0..45.0, _) => "orange",
        (45.0..70.0, _) => "yellow",
        (70.0..160.0, _) => "green",
        (160.0..195.0, _) => "teal",
        (195.0..243.0, _) => "blue",
        (243.0..300.0, _) => "purple",
        (300.0..336.0, _) => "pink",
        _ => "red",
    };
    // Many decks have several blues.
    let shade = match max + min {
        ..0.45 => "dark ",
        1.3.. => "light ",
        _ => "",
    };
    format!("{shade}{hue}")
}

/// CIE L*a*b* for the white of a screen (D65).
pub(crate) fn lab(rgb: u32) -> [f64; 3] {
    let [r, g, b] = [16, 8, 0].map(|shift| srgb_to_linear((rgb >> shift) as u8));
    let part = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let x = part((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let y = part(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let z = part((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// How different two colors look: CIEDE2000, in the words of its paper. A plain distance is far off among blues and pale colors.
pub(crate) fn apart([l1, a1, b1]: [f64; 3], [l2, a2, b2]: [f64; 3]) -> f64 {
    let pow7 = |c: f64| (c.powi(7) / (c.powi(7) + 25f64.powi(7))).sqrt();
    let g = 1.5 - 0.5 * pow7((a1.hypot(b1) + a2.hypot(b2)) / 2.0);
    let (a1, a2) = (a1 * g, a2 * g);
    let (c1, c2) = (a1.hypot(b1), a2.hypot(b2));
    let hue = |a: f64, b: f64| b.atan2(a).to_degrees().rem_euclid(360.0);
    let (h1, h2) = (hue(a1, b1), hue(a2, b2));
    let is_grey = c1 * c2 == 0.0;
    let turn = if is_grey { 0.0 } else { (h2 - h1 + 180.0).rem_euclid(360.0) - 180.0 };
    let (dl, dc, dh) = (l2 - l1, c2 - c1, 2.0 * (c1 * c2).sqrt() * (turn / 2.0).to_radians().sin());
    let (l, c) = ((l1 + l2) / 2.0, (c1 + c2) / 2.0);
    let h = if is_grey { h1 + h2 } else { h1 + turn / 2.0 };
    let cos = |deg: f64| deg.to_radians().cos();
    let t = 1.0 - 0.17 * cos(h - 30.0) + 0.24 * cos(2.0 * h) + 0.32 * cos(3.0 * h + 6.0) - 0.20 * cos(4.0 * h - 63.0);
    let sl = 1.0 + 0.015 * (l - 50.0).powi(2) / (20.0 + (l - 50.0).powi(2)).sqrt();
    let (sc, sh) = (1.0 + 0.045 * c, 1.0 + 0.015 * c * t);
    let from_blue = (h.rem_euclid(360.0) - 275.0) / 25.0;
    let rt = -2.0 * pow7(c) * (60.0 * (-from_blue.powi(2)).exp()).to_radians().sin();
    let (dl, dc, dh) = (dl / sl, dc / sc, dh / sh);
    (dl * dl + dc * dc + dh * dh + rt * dc * dh).sqrt()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::palette::{pick_contrast_text_rgb, text_on};
    use crate::highlight::Highlight;
    use crate::sequence::{compile_sequence_chart, extract_series_from_datasheet, starter_datasheet, SequenceChartKind, SequenceChartModel, PART_DOWN, PART_UP};
    use crate::style::Look;
    use cc_ooxml::persistence::RectPtBaseline;

    const WHITE: u32 = 0xFFFFFF;
    const NIGHT: u32 = 0x0B1017;

    fn near(a: u32, b: u32) -> bool {
        [16, 8, 0].iter().all(|s| (a >> s & 0xFF).abs_diff(b >> s & 0xFF) <= 1)
    }

    /// The colors of a deck in this look, as `theme_colors` of the host gives them to PowerPoint.
    pub(crate) fn theme_of(look: Look) -> [(u8, u32); 8] {
        let s = &look.style().series;
        let rgb = [s[0], s[1], s[2], s[4], s[5], s[6], look.style().ink, s[0]];
        std::array::from_fn(|i| (SLOTS[i], rgb[i]))
    }

    fn chart(look: Look) -> SequenceChartModel {
        let mut model = SequenceChartModel::new("c", SequenceChartKind::StackedColumn, RectPtBaseline { left: 40.0, top: 100.0, width: 440.0, height: 300.0 });
        model.start_in(look);
        model
    }

    #[test]
    fn a_tint_looks_as_in_the_drawings() {
        // Teal of House as in `tint-Mix-1`, navy as in the comparison the owner saw, blue of Slate on its dark slide.
        for (rgb, ground, shown) in [
            (0x0E9C8A, 0xF6F8FB, [0x0E9C8A, 0x3CAEA1, 0x6BC1B7, 0x99D3CE, 0xC8E6E4]),
            (0x12263F, 0xF6F8FB, [0x12263F, 0x405065, 0x6D7A8A, 0x9BA4B0, 0xC8CED5]),
            (0x3B82F6, NIGHT, [0x3B82F6, 0x316BC9, 0x28549D, 0x1E3E70, 0x152744]),
        ] {
            for (pct, shown) in STEPS.into_iter().zip(shown) {
                let got = tinted(rgb, pct, ground);
                assert!(near(got, shown), "{rgb:06X} at {pct}: {got:06X} is not {shown:06X}");
            }
        }
    }

    #[test]
    fn a_tint_goes_towards_the_slide() {
        for look in Look::ALL {
            let ground = look.style().ground;
            for (slot, rgb) in theme_of(look) {
                let contrast = STEPS.map(|pct| contrast_ratio(tinted(rgb, pct, ground), ground));
                assert_eq!(tinted(rgb, 100, ground), rgb);
                assert!(contrast.windows(2).all(|pair| pair[1] < pair[0]), "{look:?} {slot}: {contrast:?}");
            }
        }
        assert_eq!(STEPS.map(|pct| tinted(WHITE, pct, WHITE)), [WHITE; 5], "white as accent 3 of a client stays white");
        assert_eq!([tinted(0, 60, WHITE), tinted(0, 0, NIGHT)], [0x666666, NIGHT], "to the color of the slide itself, also a dark one");
    }

    #[test]
    fn text_on_a_tint_can_be_read() {
        let mut needs_black = 0;
        for look in Look::ALL {
            let ground = look.style().ground;
            for (_, rgb) in theme_of(look) {
                for pct in STEPS {
                    let fill = tinted(rgb, pct, ground);
                    let (text, usual) = (text_on(fill), pick_contrast_text_rgb(fill));
                    assert!(contrast_ratio(text, fill) >= 4.5, "{look:?}: {text:06X} on {fill:06X}");
                    let is_enough = contrast_ratio(usual, fill) >= 4.5;
                    assert_eq!(text, if is_enough { usual } else { 0 }, "black only where nothing else is left");
                    needs_black += !is_enough as usize;
                }
            }
        }
        assert!(needs_black > 0, "or black would not be needed at all");
    }

    #[test]
    fn two_equal_colors_of_a_theme_are_one() {
        let house = deck_colors(&theme_of(Look::HOUSE), WHITE);
        assert_eq!(house.iter().map(|c| c.slot).collect::<Vec<_>>(), [5, 6, 7, 8, 9, 10, 13], "Text 2 is accent 1");
        let odd = deck_colors(&[(5, 0x2E8B57), (6, 0x2E8B57), (7, WHITE), (8, 0xC00000), (13, 0), (15, WHITE)], WHITE);
        let names: Vec<_> = odd.iter().map(|c| (c.slot, c.name.as_str())).collect();
        assert_eq!(names, [(5, "Color 1, green"), (7, "Color 2, white"), (8, "Color 3, red"), (13, "Color 4, black")]);
        assert_eq!((odd[1].rgb, odd[1].steps), (WHITE, [WHITE; 5]), "shown as it is");
        assert_eq!(odd[3].steps, [0, 0x333333, 0x666666, 0x999999, 0xCCCCCC]);
    }

    #[test]
    fn a_color_has_the_name_people_use() {
        for (rgb, name) in [
            (0x12263F, "dark blue"), (0x6FB6EE, "light blue"), (0x4E5FA8, "blue"), (0x0000FF, "blue"), (0xA9A3E0, "light purple"), (0x0E9C8A, "teal"), (0x15803D, "green"), (0xD97706, "orange"), (0xFFC000, "yellow"), (0xDC2626, "red"), (0x5E1020, "dark red"),
            (0x7030A0, "purple"), (0xE83E8C, "pink"), (0x8C4A2F, "brown"), (0xA5A5A5, "grey"), (0x0B1017, "black"), (0xF8F8F8, "white"),
        ] {
            assert_eq!(color_name(rgb), name, "{rgb:06X}");
        }
    }

    #[test]
    fn the_note_tells_of_a_mix_up_and_of_a_color_that_is_lost() {
        let others = |list: &[(&str, u32)]| list.iter().map(|(name, rgb)| (name.to_string(), *rgb)).collect::<Vec<_>>();
        let rest = others(&[("Core", 0x12263F), ("Rest", 0xB4C7E7), ("New", 0xB9C9E6)]);
        assert_eq!(looks_like(0xB4C7E6, &rest), Some("Rest"), "the nearest one");
        assert_eq!(looks_like(0x0E9C8A, &rest), None);
        // Pairs of the paper on CIEDE2000 (Sharma, Wu, Dalal), here as the numbers of its table 1.
        for (a, b, distance) in [([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425), ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492), ([2.0776, 0.0795, -1.135], [0.9033, -0.0636, -0.5514], 0.9082)] {
            assert!((apart(a, b) - distance).abs() < 1e-4, "{a:?} {b:?}: {}", apart(a, b));
        }
        assert!(is_hard_to_see(0xF2F2F2, WHITE) && is_hard_to_see(0x10151C, NIGHT));
        assert!(!is_hard_to_see(0xE0E0E0, WHITE));
    }

    #[test]
    fn a_chart_keeps_the_number_of_a_color() {
        let mut model = chart(Look::HOUSE);
        model.highlight = Some(Highlight::Series(0));
        model.set_tint(2, Tint { slot: 7, pct: 60 }, &theme_of(Look::HOUSE));
        let (house, slate) = (Look::HOUSE.style(), Look::SLATE.style());
        assert_eq!((model.part_color(2), model.highlight), (tinted(house.series[2], 60, house.ground), None));
        model.change_look(Look::SLATE);
        model.refresh_tints(&theme_of(Look::SLATE));
        assert_eq!(model.part_color(2), tinted(slate.series[2], 60, slate.ground));
        assert!(contrast_ratio(model.part_color(2), slate.ground) < contrast_ratio(slate.series[2], slate.ground), "paler is darker now");
        model.ground_rgb = Some(WHITE);
        model.refresh_tints(&theme_of(Look::SLATE));
        assert_eq!(model.part_color(2), tinted(slate.series[2], 60, WHITE), "the slide counts, not the theme");
        model.refresh_tints(&[(5, 0x123456)]);
        assert_eq!(model.part_color(2), tinted(slate.series[2], 60, WHITE), "a color that is not known leaves what is there");
    }

    #[test]
    fn a_part_can_have_a_tint_of_its_own_color() {
        let mut model = chart(Look::HOUSE);
        let (house, slate) = (Look::HOUSE.style(), Look::SLATE.style());
        assert!(!theme_of(Look::HOUSE).iter().any(|(_, rgb)| *rgb == house.series[3]), "PowerPoint has no number for this one");
        model.set_tint(3, Tint { slot: OWN, pct: 60 }, &[]);
        model.set_tint(PART_DOWN, Tint { slot: OWN, pct: 40 }, &[]);
        assert_eq!([model.part_color(3), model.part_color(PART_DOWN)], [tinted(house.series[3], 60, house.ground), tinted(house.loss, 40, house.ground)]);
        model.change_look(Look::SLATE);
        model.refresh_tints(&theme_of(Look::SLATE));
        assert_eq!([model.part_color(3), model.part_color(PART_DOWN)], [tinted(slate.series[3], 60, slate.ground), tinted(slate.loss, 40, slate.ground)]);
        model.set_tint(3, Tint { slot: OWN, pct: 100 }, &[]);
        assert_eq!(model.part_color(3), slate.series[3], "the way back");
    }

    #[test]
    fn a_picked_color_of_before_stays() {
        let colors = theme_of(Look::HOUSE);
        let mut model = chart(Look::HOUSE);
        model.set_part_color(1, colors[1].1);
        model.set_tint(2, Tint { slot: 7, pct: 60 }, &colors);
        model.set_part_color(2, 0x123456);
        assert!(model.tints.is_empty(), "a plain color ends a tint");
        model.change_look(Look::SLATE);
        model.refresh_tints(&theme_of(Look::SLATE));
        assert_eq!([model.part_color(1), model.part_color(2)], [colors[1].1, 0x123456], "also one that was a color of the deck");
    }

    #[test]
    fn an_older_plugin_finds_the_color() {
        let mut model = chart(Look::HOUSE);
        assert!(serde_json::to_value(&model).unwrap().get("tints").is_none(), "a chart without tints is saved as before");
        model.set_tint(0, Tint { slot: 6, pct: 40 }, &theme_of(Look::HOUSE));
        let mut json = serde_json::to_value(&model).unwrap();
        assert_eq!(serde_json::from_value::<SequenceChartModel>(json.clone()).unwrap(), model);
        assert!(json.as_object_mut().unwrap().remove("tints").is_some());
        let older: SequenceChartModel = serde_json::from_value(json).unwrap();
        let data = extract_series_from_datasheet(&starter_datasheet("s", model.kind));
        assert_eq!(compile_sequence_chart(&older, &data, None), compile_sequence_chart(&model, &data, None));
    }

    #[test]
    fn a_series_is_told_that_it_looks_like_another() {
        let mut model = chart(Look::HOUSE);
        let data = extract_series_from_datasheet(&starter_datasheet("s", model.kind));
        let name = data.series[2].name.clone();
        assert_eq!(model.looks_like(&data, 0), None);
        model.set_part_color(0, model.part_color(2));
        assert_eq!(model.looks_like(&data, 0), Some(name));
        assert_eq!(model.looks_like(&data, PART_UP), None, "gains, losses and the total have no name of their own");
        model.kind = SequenceChartKind::Gantt;
        assert_eq!(model.looks_like(&data, 0), None, "bars of a plan may be alike");
    }

    #[test]
    fn the_notes_stay_as_rare_as_in_the_drawings() {
        let (mut alike, mut faint) = (0, 0);
        for look in Look::ALL {
            let (series, ground) = (&look.style().series[..8], look.style().ground);
            faint += series.iter().flat_map(|rgb| STEPS.map(|pct| tinted(*rgb, pct, ground))).filter(|rgb| is_hard_to_see(*rgb, ground)).count();
            let named: Vec<(String, u32)> = series[..4].iter().map(|rgb| (String::new(), *rgb)).collect();
            for i in 0..4 {
                let others = [&named[..i], &named[i + 1..]].concat();
                alike += STEPS[1..].iter().filter(|pct| looks_like(tinted(series[i], **pct, ground), &others).is_some()).count();
            }
        }
        assert_eq!((alike, faint), (11, 21), "of 96 with the first four colors of each theme, and of 240 with eight");
    }
}
