//! A diagram style as a small file. Anybody may send one, so everything in it has a limit.

use super::super::{Role, State};
use super::words::{shown, Word};
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;

/// A diagram style, as its file has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Make {
    pub name: String,
    pub help: String,
    pub corner: f64,
    /// Between two parts that touch. Below 0 they lap.
    pub gap: f64,
    pub roles: BTreeMap<Case, Rule>,
    /// Chosen from pictures, so it is judged as the hand of a theme. No file can say that of itself.
    #[serde(skip)]
    pub(super) is_chosen: bool,
}

/// In the file in lower case. The first three go before what a shape is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    Marked,
    Back,
    Empty,
    Part,
    Heading,
    Body,
    Measure,
    Ring,
    Layer,
    Tile,
    Core,
    Flow,
    Area,
    Fold,
    Road,
    Line,
    Mark,
}

/// What is not there stays as in Plain. A line of 0 pt is no line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub fill: Option<Fill>,
    pub line: Option<Edge>,
}

/// `"own"` alone, or a run of colors.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Fill {
    Flat(Word),
    Run(Run),
}

// By hand: serde's own way through an untagged enum loses the name of what is wrong.
impl<'de> Deserialize<'de> for Fill {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Fill, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Fill;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a color word or a run")
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Fill, E> {
                Word::try_from(text.to_string())
                    .map(Fill::Flat)
                    .map_err(E::custom)
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Fill, A::Error> {
                Run::deserialize(MapAccessDeserializer::new(map)).map(Fill::Run)
            }
        }
        from.deserialize_any(Either)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    /// Across the part itself, once across the whole figure, or away from its middle.
    #[serde(rename = "run")]
    pub over: Over,
    /// Clockwise from left to right, as PowerPoint has it.
    pub angle: f64,
    /// In percent: how much of a run over the figure each part has for itself.
    #[serde(default)]
    pub fold: f64,
    /// Place in percent, color, how clear in percent.
    pub stops: Vec<(f64, Word, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Over {
    Part,
    Figure,
    Center,
}

/// Color, weight in pt, how clear in percent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge(pub Word, pub f64, pub f64);

const MOST_BYTES: usize = 1 << 16;
const OURS: [&str; 4] = ["theme's own", "soft light", "colored glass", "plain"];

fn in_words(err: &serde_json::Error) -> String {
    let text = err.to_string();
    let what = text
        .rsplit_once(" at line ")
        .map_or(text.as_str(), |(what, _)| what);
    let word = what.split('`').nth(1).map(shown);
    let why = match word {
        _ if what == "number out of range" => "A number is far too big.".into(),
        _ if err.is_syntax() || err.is_eof() => {
            "A comma, a bracket or a straight quote (\") is missing or one too many.".into()
        }
        Some(word) if what.starts_with("unknown") => {
            format!("“{word}” is not a word for diagram styles. Check how it is written.")
        }
        // Its line would be the last one.
        Some(word) if what.starts_with("missing field") => return format!("“{word}” is missing."),
        _ if what.starts_with('“') => what.into(),
        _ => "Something does not fit there.".into(),
    };
    if err.line() > 0 {
        format!("{why} Look at line {}.", err.line())
    } else {
        why
    }
}

fn within(of: &str, what: &str, value: f64, range: RangeInclusive<f64>) -> Result<(), String> {
    if range.contains(&value) {
        return Ok(());
    }
    Err(format!(
        "{of}“{what}” must be from {} to {}.",
        range.start(),
        range.end()
    ))
}

impl Make {
    /// Reads and checks. The error is a sentence for the user.
    pub fn read(json: &str) -> Result<Make, String> {
        let make = Make::parsed(json)?;
        let name = make.name.trim().to_lowercase().replace('’', "'");
        if OURS.contains(&name.as_str()) {
            return Err(format!(
                "“{}” is the name of a style that is built in. Choose another name.",
                make.name.trim()
            ));
        }
        Ok(make)
    }

    /// Without the check of the name, for our own files.
    pub(super) fn parsed(json: &str) -> Result<Make, String> {
        if json.len() > MOST_BYTES {
            return Err("It is too big. A style file can have up to 64 KB.".into());
        }
        // Some editors start a file with this mark.
        let make: Make = serde_json::from_str(json.trim_start_matches('\u{feff}'))
            .map_err(|err| in_words(&err))?;
        make.check()?;
        Ok(make)
    }

    fn check(&self) -> Result<(), String> {
        let is_line = |text: &str, most: usize| {
            text.chars().count() <= most && !text.contains(char::is_control)
        };
        if self.name.trim().is_empty() || !is_line(&self.name, 40) {
            return Err("The name needs 1 to 40 letters and no line breaks.".into());
        }
        if !is_line(&self.help, 120) {
            return Err("The help line can have up to 120 letters and no line breaks.".into());
        }
        within("", "corner", self.corner, 0.0..=20.0)?;
        within("", "gap", self.gap, -8.0..=8.0)?;
        for (case, rule) in &self.roles {
            let of = format!("“{}”: ", format!("{case:?}").to_lowercase());
            if let Some(Fill::Run(run)) = &rule.fill {
                within(&of, "angle", run.angle, -360.0..=360.0)?;
                within(&of, "fold", run.fold, 0.0..=100.0)?;
                if !(1..=10).contains(&run.stops.len()) {
                    return Err(format!(
                        "“{}” needs 1 to 10 colors in its run.",
                        format!("{case:?}").to_lowercase()
                    ));
                }
                let mut last = 0.0;
                for &(place, _, clear) in &run.stops {
                    if !(last..=100.0).contains(&place) {
                        return Err(format!("{of}the places of a run must rise from 0 to 100."));
                    }
                    last = place;
                    within(&of, "how clear", clear, 0.0..=100.0)?;
                }
            }
            if let Some(Edge(_, weight, clear)) = rule.line {
                within(&of, "weight", weight, 0.0..=6.0)?;
                within(&of, "how clear", clear, 0.0..=100.0)?;
            }
        }
        Ok(())
    }

    /// The rule for a shape, or that of the role that stands in for it. `None`: as in Plain.
    pub fn rule(&self, role: Role, state: State) -> Option<&Rule> {
        let own: &[Case] = match role {
            Role::Part => &[Case::Part],
            Role::Heading => &[Case::Heading, Case::Part],
            Role::Body => &[Case::Body],
            Role::Measure => &[Case::Measure, Case::Body],
            Role::Ring => &[Case::Ring, Case::Part],
            Role::Layer => &[Case::Layer, Case::Ring, Case::Part],
            Role::Tile => &[Case::Tile, Case::Body],
            Role::Core => &[Case::Core, Case::Part],
            Role::Flow => &[Case::Flow, Case::Part],
            Role::Area => &[Case::Area, Case::Part],
            Role::Fold => &[Case::Fold, Case::Part],
            Role::Road => &[Case::Road],
            Role::Line => &[Case::Line],
            Role::Mark => &[Case::Mark],
            Role::Icon | Role::Words => &[],
        };
        // Only what carries the figure shows its state by a rule of its own.
        let has_states = matches!(
            role,
            Role::Part
                | Role::Heading
                | Role::Ring
                | Role::Layer
                | Role::Area
                | Role::Flow
                | Role::Core
                | Role::Fold
        );
        let cases: &[Case] = match state {
            State::Marked if has_states => &[Case::Marked, Case::Part],
            State::Back if has_states => &[Case::Back],
            State::Empty if has_states => &[Case::Empty],
            _ => own,
        };
        cases.iter().find_map(|case| self.roles.get(case))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r##"{"name":"Mine","help":"Soft.","corner":8,"gap":3,"roles":{
        "part":{"fill":{"run":"figure","angle":52,"fold":25,"stops":[[0,"now+5",0],[100,"own>white@18",10]]},"line":["ground",1.5,0]},
        "line":{"fill":"own"}}}"##;

    fn word(text: &str) -> Word {
        Word::try_from(text.to_string()).unwrap()
    }

    #[test]
    fn a_file_is_read() {
        let stops = vec![
            (0.0, word("now+5"), 0.0),
            (100.0, word("own>white@18"), 10.0),
        ];
        let part = Rule {
            fill: Some(Fill::Run(Run {
                over: Over::Figure,
                angle: 52.0,
                fold: 25.0,
                stops,
            })),
            line: Some(Edge(word("ground"), 1.5, 0.0)),
        };
        let line = Rule {
            fill: Some(Fill::Flat(word("own"))),
            line: None,
        };
        let expected = Make {
            name: "Mine".into(),
            help: "Soft.".into(),
            corner: 8.0,
            gap: 3.0,
            roles: [(Case::Part, part), (Case::Line, line)].into(),
            is_chosen: false,
        };
        let read = Make::read(&format!("\u{feff}{FULL}")).unwrap();
        assert_eq!(read, expected);
        assert_eq!(
            Make::read(&serde_json::to_string(&read).unwrap()).unwrap(),
            read
        );
    }

    #[test]
    fn what_is_wrong_is_said() {
        let file = |roles: &str| {
            format!(r#"{{"name":"Mine","help":"","corner":0,"gap":0,"roles":{roles}}}"#)
        };
        let fill = |run: &str| file(&format!(r#"{{"part":{{"fill":{run}}}}}"#));
        let stops = |stops: &str| fill(&format!(r#"{{"run":"part","angle":0,"stops":[{stops}]}}"#));
        let head = |from: &str, to: &str| file("{}").replace(from, to);
        let table = [
            (
                head("Mine", ""),
                "The name needs 1 to 40 letters and no line breaks.",
            ),
            (
                head("Mine", &"a".repeat(41)),
                "The name needs 1 to 40 letters",
            ),
            (head("Mine", "a\\nb"), "The name needs 1 to 40 letters"),
            (
                head("Mine", "plain "),
                "is the name of a style that is built in",
            ),
            (
                head("Mine", "THEME’S OWN"),
                "is the name of a style that is built in",
            ),
            (
                head(r#""help":"""#, &format!(r#""help":"{}""#, "a".repeat(121))),
                "The help line can have up to 120 letters",
            ),
            (
                head(r#""corner":0"#, r#""corner":21"#),
                "“corner” must be from 0 to 20.",
            ),
            (
                head(r#""gap":0"#, r#""gap":-9"#),
                "“gap” must be from -8 to 8.",
            ),
            (
                head(r#""gap":0"#, r#""gap":1e999"#),
                "A number is far too big.",
            ),
            (head(r#""gap":0,"#, ""), "“gap” is missing."),
            (
                head(r#""gap":0"#, r#""gap":0,"shade":1"#),
                "“shade” is not a word for diagram styles.",
            ),
            (
                head(r#""gap":0"#, r#""gap":"0""#),
                "Something does not fit there.",
            ),
            (head("}", ""), "is missing or one too many"),
            (
                file(r#"{"heding":{}}"#),
                "“heding” is not a word for diagram styles.",
            ),
            (
                file(r#"{"part":{"glow":1}}"#),
                "“glow” is not a word for diagram styles.",
            ),
            (fill(r#""own>whit@18""#), "“whit” is not a color word."),
            (
                fill(r#""own+200""#),
                "“own+200”: steps go from -100 to 100.",
            ),
            (
                fill(r#""own>ink@200""#),
                "“own>ink@200”: a mix is a whole number from 0 to 100.",
            ),
            (fill("7"), "Something does not fit there."),
            (
                fill(r#"{"run":"parts","angle":0,"stops":[]}"#),
                "“parts” is not a word for diagram styles.",
            ),
            (stops(""), "“part” needs 1 to 10 colors in its run."),
            (
                stops(&[r#"[0,"own",0]"#; 11].join(",")),
                "“part” needs 1 to 10 colors",
            ),
            (
                stops(r#"[60,"own",0],[50,"own",0]"#),
                "“part”: the places of a run must rise from 0 to 100.",
            ),
            (
                stops(r#"[101,"own",0]"#),
                "“part”: the places of a run must rise",
            ),
            (
                stops(r#"[0,"own",101]"#),
                "“part”: “how clear” must be from 0 to 100.",
            ),
            (
                fill(r#"{"run":"part","angle":361,"stops":[[0,"own",0]]}"#),
                "“part”: “angle” must be from -360 to 360.",
            ),
            (
                fill(r#"{"run":"part","angle":0,"fold":-1,"stops":[[0,"own",0]]}"#),
                "“part”: “fold” must be from 0 to 100.",
            ),
            (
                file(r#"{"mark":{"line":["ink",7,0]}}"#),
                "“mark”: “weight” must be from 0 to 6.",
            ),
            (
                file(r#"{"mark":{"line":["ink",1,-1]}}"#),
                "“mark”: “how clear” must be from 0 to 100.",
            ),
            (" ".repeat(70_000), "It is too big."),
        ];
        for (json, why) in table {
            let said = Make::read(&json).unwrap_err();
            assert!(
                said.contains(why),
                "{}: {said}",
                &json[..json.len().min(200)]
            );
        }
        assert!(
            Make::read(&stops(r#"[50,"own",0],[50,"ink",0]"#)).is_ok(),
            "two places may be equal"
        );
        assert!(
            Make::parsed(&head("Mine", "Soft Light")).is_ok(),
            "ours have these names"
        );
    }

    #[test]
    fn another_role_stands_in() {
        use Role::*;
        let roles = [
            Part, Heading, Body, Measure, Ring, Layer, Tile, Core, Flow, Area, Fold, Road, Line,
            Mark, Icon, Words,
        ];
        let flat = |text: &str| Rule {
            fill: Some(Fill::Flat(word(text))),
            line: None,
        };
        let make = |cases: &[(Case, &str)]| Make {
            name: "Mine".into(),
            help: String::new(),
            corner: 0.0,
            gap: 0.0,
            is_chosen: false,
            roles: cases
                .iter()
                .map(|&(case, text)| (case, flat(text)))
                .collect(),
        };
        let got = |m: &Make, role, state| m.rule(role, state).cloned();

        let two = make(&[(Case::Part, "s1"), (Case::Body, "s2")]);
        for role in roles {
            for state in [State::Usual, State::Marked, State::Back, State::Empty] {
                let ruled = matches!(
                    role,
                    Part | Heading | Ring | Layer | Core | Flow | Area | Fold
                );
                let expected = match role {
                    Body => Some("s2"),
                    Measure | Tile => Some("s2"),
                    Road | Line | Mark | Icon | Words => None,
                    _ if ruled && matches!(state, State::Back | State::Empty) => None,
                    _ => Some("s1"),
                };
                assert_eq!(
                    got(&two, role, state),
                    expected.map(flat),
                    "{role:?} {state:?}"
                );
            }
        }

        let states = make(&[
            (Case::Marked, "s1"),
            (Case::Back, "s2"),
            (Case::Empty, "s3"),
            (Case::Ring, "s4"),
            (Case::Body, "s5"),
        ]);
        assert_eq!(got(&states, Heading, State::Marked), Some(flat("s1")));
        assert_eq!(got(&states, Flow, State::Back), Some(flat("s2")));
        assert_eq!(got(&states, Part, State::Empty), Some(flat("s3")));
        assert_eq!(
            got(&states, Layer, State::Usual),
            Some(flat("s4")),
            "a layer takes the ring first"
        );
        assert_eq!(got(&states, Body, State::Back), Some(flat("s5")));
        assert_eq!(got(&states, Measure, State::Back), Some(flat("s5")));
        assert_eq!(got(&states, Icon, State::Marked), None);
    }
}
