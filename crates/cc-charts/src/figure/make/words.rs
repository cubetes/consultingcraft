//! The color words of a diagram style, and what they stand for in a figure.

use super::super::common::Paint;
use super::super::Colors;
use crate::palette::{contrast_ratio, relative_luminance, seen_on};
use crate::style::mix;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Base {
    Now,
    Own,
    Glass,
    Ground,
    Ink,
    Accent,
    Soft,
    Card,
    White,
    Black,
    Lamp,
    Series(usize),
    Pattern(usize),
}

const NAMED: [(&str, Base); 11] = [
    ("now", Base::Now),
    ("own", Base::Own),
    ("glass", Base::Glass),
    ("ground", Base::Ground),
    ("ink", Base::Ink),
    ("accent", Base::Accent),
    ("soft", Base::Soft),
    ("card", Base::Card),
    ("white", Base::White),
    ("black", Base::Black),
    ("lamp", Base::Lamp),
];

/// `now+5`, `own>white@18`, `s7`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Word {
    base: Base,
    lighter: f64,
    mixed: Vec<(Base, u32)>,
}

/// A word from a file, short and harmless enough to stand in a message.
pub(super) fn shown(word: &str) -> String {
    word.chars().filter(|c| !c.is_control()).take(40).collect()
}

fn base(name: &str) -> Result<Base, String> {
    let numbered = |letter, from| {
        name.strip_prefix(letter)
            .filter(|n| n.len() == 1)
            .and_then(|n| n.parse().ok())
            .filter(|n| *n >= from)
    };
    let named = NAMED
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, base)| *base);
    named
        .or_else(|| numbered('s', 1).map(Base::Series))
        .or_else(|| numbered('p', 0).map(Base::Pattern))
        .ok_or_else(|| format!("“{}” is not a color word.", shown(name)))
}

impl TryFrom<String> for Word {
    type Error = String;

    fn try_from(text: String) -> Result<Word, String> {
        let mut parts = text.split('>');
        let first = parts.next().unwrap_or_default();
        let (name, steps) = first.split_at(first.find(['+', '-']).unwrap_or(first.len()));
        let lighter = match steps {
            "" => 0.0,
            _ => steps
                .parse()
                .ok()
                .filter(|n| (-100.0..=100.0).contains(n))
                .ok_or_else(|| format!("“{}”: steps go from -100 to 100.", shown(&text)))?,
        };
        let mixed = parts.map(|part| {
            let (name, share) = part.split_once('@').unwrap_or((part, ""));
            let base = base(name)?;
            let share = share.parse().ok().filter(|n| *n <= 100).ok_or_else(|| {
                format!("“{}”: a mix is a whole number from 0 to 100.", shown(&text))
            })?;
            Ok((base, share))
        });
        let word = Word {
            base: base(name)?,
            lighter,
            mixed: mixed.collect::<Result<_, String>>()?,
        };
        if word.mixed.len() > 4 {
            return Err(format!("“{}” can have up to 4 mixes.", shown(&text)));
        }
        Ok(word)
    }
}

impl fmt::Display for Base {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Base::Series(n) => write!(f, "s{n}"),
            Base::Pattern(n) => write!(f, "p{n}"),
            named => f.write_str(
                NAMED
                    .iter()
                    .find(|(_, base)| base == named)
                    .map_or("", |(name, _)| name),
            ),
        }
    }
}

impl From<Word> for String {
    fn from(word: Word) -> String {
        let steps = if word.lighter == 0.0 {
            String::new()
        } else {
            format!("{:+}", word.lighter)
        };
        let mixed: String = word
            .mixed
            .iter()
            .map(|(base, share)| format!(">{base}@{share}"))
            .collect();
        format!("{}{steps}{mixed}", word.base)
    }
}

/// The colors a word can name, for one figure.
pub struct Names<'a> {
    colors: Colors<'a>,
    /// As the figure writes with it, which is not always as the theme has it.
    ink: u32,
}

impl Names<'_> {
    pub fn new(colors: Colors) -> Names {
        Names {
            colors,
            ink: Paint::new(colors).ink,
        }
    }

    /// The two colors that words have on a fill.
    pub fn dark_and_light(&self) -> [u32; 2] {
        if contrast_ratio(self.colors.ground, 0) >= contrast_ratio(self.colors.ground, 0xFFFFFF) {
            [self.ink, 0xFFFFFF]
        } else {
            [self.colors.ground, self.ink]
        }
    }

    /// `now` is the fill in Plain, `own` the full color it stands for.
    pub fn color(&self, word: &Word, now: u32, own: u32) -> u32 {
        let mut color = self.named(word.base, now, own);
        if word.lighter != 0.0 {
            let light = lightness(color);
            // Smaller steps close to white and black, so that pale levels do not all end up alike.
            let share = (light.min(100.0 - light) / 35.0).clamp(0.3, 1.0);
            color = tone(color, light + word.lighter * share);
        }
        word.mixed.iter().fold(color, |color, &(base, share)| {
            mix(color, self.named(base, now, own), share)
        })
    }

    fn named(&self, base: Base, now: u32, own: u32) -> u32 {
        let style = self.colors.style;
        let nth = |list: &[u32], n: usize| {
            list.get(n % list.len().max(1))
                .copied()
                .unwrap_or(style.accent)
        };
        match base {
            Base::Now => now,
            Base::Own => own,
            // As light as in Plain. But a dark color that is mixed with a light ground turns grey, and a pane does not.
            Base::Glass => mix(tone(own, lightness(now)), now, 65),
            Base::Ground => self.colors.ground,
            Base::Ink => self.ink,
            Base::Accent => style.accent,
            Base::Soft => style.soft,
            Base::Card => style.card,
            Base::White => 0xFFFFFF,
            Base::Black => 0,
            Base::Lamp => {
                let brightest = style
                    .pattern_colors
                    .iter()
                    .copied()
                    .max_by(|a, b| relative_luminance(*a).total_cmp(&relative_luminance(*b)));
                brightest
                    .filter(|c| contrast_ratio(*c, self.ink) >= 7.0)
                    .unwrap_or_else(|| tone(own, 78.0))
            }
            Base::Series(n) => seen_on(nth(&style.series, n - 1), self.colors.ground),
            Base::Pattern(n) => nth(&style.pattern_colors, n),
        }
    }
}

/// How light a color looks, from 0 (black) to 100 (white).
pub fn lightness(rgb: u32) -> f64 {
    looks(relative_luminance(rgb))
}

/// The same for a relative luminance.
pub(super) fn looks(y: f64) -> f64 {
    if y > 0.008856 {
        116.0 * y.cbrt() - 16.0
    } else {
        903.3 * y
    }
}

/// How different two colors look: their distance in CIELAB. Under 10 is hard to see across a slide.
pub(super) fn apart(a: u32, b: u32) -> f64 {
    let lab = |rgb: u32| {
        let [r, g, b] = [16, 8, 0].map(|shift| {
            let v = f64::from(rgb >> shift & 0xFF) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        // As shares of the white of a screen (D65).
        let [x, y, z] = [
            (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505,
            0.2126 * r + 0.7152 * g + 0.0722 * b,
            (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089,
        ]
        .map(|t| {
            if t > 0.008856 {
                t.cbrt()
            } else {
                7.787 * t + 16.0 / 116.0
            }
        });
        [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
    };
    let (a, b) = (lab(a), lab(b));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// The color of the same hue that looks `to` light.
pub fn tone(own: u32, to: f64) -> u32 {
    let channels = [16, 8, 0].map(|shift| f64::from(own >> shift & 0xFF) / 255.0);
    let [r, g, b] = channels;
    let middle = (r.max(g).max(b) + r.min(g).min(b)) / 2.0;
    let room = |l: f64| 1.0 - (2.0 * l - 1.0).abs();
    // The same hue and saturation (HSL) at another lightness.
    let at = |x: f64, l: f64| {
        l + if room(middle) > 0.0 {
            (x - middle) * room(l) / room(middle)
        } else {
            0.0
        }
    };
    let rgb = |channel: &dyn Fn(f64) -> f64| {
        channels.iter().fold(0, |out, &x| {
            out << 8 | (channel(x) * 255.0).round().clamp(0.0, 255.0) as u32
        })
    };
    let is_darker = to < lightness(own);
    // 0 is black or the color itself, 1 is the color itself or white.
    let way = |k: f64| {
        if is_darker {
            // Half way between less light, which turns dull, and less lightness, which turns loud.
            rgb(&|x| (at(x, middle * k) + x * k) / 2.0)
        } else {
            rgb(&|x| at(x, middle + (1.0 - middle) * k))
        }
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let k = (low + high) / 2.0;
        if lightness(way(k)) < to {
            low = k;
        } else {
            high = k;
        }
    }
    let off = |c: &u32| (lightness(*c) - to).abs();
    let (below, above) = (way(low), way(high));
    if off(&below) < off(&above) {
        below
    } else {
        above
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Look;

    fn word(text: &str) -> Word {
        Word::try_from(text.to_string()).unwrap()
    }

    fn hue(rgb: u32) -> (f64, u32) {
        let [r, g, b] = [16, 8, 0].map(|shift| f64::from(rgb >> shift & 0xFF));
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let sixth = if max == min {
            0.0
        } else if max == r {
            (g - b) / (max - min)
        } else if max == g {
            2.0 + (b - r) / (max - min)
        } else {
            4.0 + (r - g) / (max - min)
        };
        ((sixth * 60.0).rem_euclid(360.0), (max - min) as u32)
    }

    #[test]
    fn glass_has_more_color_than_a_mix() {
        let style = Look::HOUSE.style();
        let colors = Colors {
            style,
            ground: style.ground,
        };
        let own = style.series[0];
        for share in [16, 40, 75] {
            let now = mix(own, style.ground, share);
            let glass = Names::new(colors).color(&word("glass"), now, own);
            assert!(
                (lightness(glass) - lightness(now)).abs() < 1.5,
                "{glass:06X}"
            );
            assert!((hue(glass).0 - hue(own).0).abs() < 4.0, "{glass:06X}");
            assert!(hue(glass).1 > hue(now).1 + 8, "{glass:06X} and {now:06X}");
        }
    }

    #[test]
    fn a_tone_keeps_its_hue() {
        for color in Look::ALL
            .into_iter()
            .flat_map(|look| look.style().series.clone())
        {
            for to in (10..=95).step_by(5).map(f64::from) {
                let got = tone(color, to);
                assert!(
                    (lightness(got) - to).abs() <= 0.5,
                    "{color:06X} at {to}: {got:06X} has {}",
                    lightness(got)
                );
                let ((was, strong), (is, chroma)) = (hue(color), hue(got));
                let apart = ((was - is + 540.0) % 360.0 - 180.0).abs();
                assert!(
                    strong <= 12 || chroma <= 12 || apart <= 12.0,
                    "{color:06X} at {to}: {got:06X} is {apart} degrees off"
                );
            }
        }
        assert_eq!((tone(0x123456, 0.0), tone(0x123456, 100.0)), (0, 0xFFFFFF));
        assert_eq!((tone(0xFFFFFF, 0.0), tone(0, 100.0)), (0, 0xFFFFFF));
    }

    #[test]
    fn colors_are_as_far_apart_as_they_look() {
        // Lab of red, green and blue on a screen: (53.2, 80.1, 67.2), (87.7, -86.2, 83.2), (32.3, 79.2, -107.9).
        let pairs = [
            (0xFFFFFF, 0, 100.0),
            (0x808080, 0x808080, 0.0),
            (0xFF0000, 0x00FF00, 170.6),
            (0xFF0000, 0x0000FF, 176.3),
        ];
        for (a, b, far) in pairs {
            let got = apart(a, b);
            assert!((got - far).abs() < 0.5, "{a:06X} {b:06X}: {got}");
        }
    }

    #[test]
    fn now_alone_is_now() {
        let style = Look::HOUSE.style();
        let names = Names::new(Colors {
            style,
            ground: style.ground,
        });
        let said = |text: &str| names.color(&word(text), 0x336699, 0xAA2244);
        assert_eq!(
            (said("now"), said("now+0"), said("own")),
            (0x336699, 0x336699, 0xAA2244)
        );
        assert_eq!(said("own>white@18"), mix(0xAA2244, 0xFFFFFF, 18));
        assert_eq!(
            said("own>white@18>black@5"),
            mix(mix(0xAA2244, 0xFFFFFF, 18), 0, 5)
        );
        assert_eq!(
            (said("s1"), said("p0")),
            (style.series[0], style.pattern_colors[0])
        );
        assert_eq!(
            said("p9"),
            style.pattern_colors[9 % style.pattern_colors.len()]
        );
        assert!(
            lightness(said("now+8")) > lightness(0x336699)
                && lightness(said("now-8")) < lightness(0x336699)
        );
        assert!(said("white-10") != 0xFFFFFF && said("black+10") != 0);
    }

    #[test]
    fn a_word_is_written_as_it_is_read() {
        for text in [
            "now",
            "now+5",
            "lamp-2.5",
            "own>white@18",
            "s7>p0@0>ink@100",
        ] {
            assert_eq!(String::from(word(text)), text);
        }
        for text in [
            "",
            "s0",
            "s10",
            "p",
            "Own",
            "own+",
            "own+101",
            "own+nan",
            "own>white",
            "own>white@101",
            "own>white@1.5",
            "own>now+1@5",
            "own>ink@1>ink@1>ink@1>ink@1>ink@1",
        ] {
            assert!(Word::try_from(text.to_string()).is_err(), "{text}");
        }
    }
}
