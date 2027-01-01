//! Small dialogs. The overlay draws them from this description and sends back what was entered.

use cc_charts::style::Rgb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Default, Serialize)]
pub(crate) struct Dialog {
    /// Comes back with the answer. Without one it is a message, and nothing comes back.
    pub id: &'static str,
    pub title: String,
    pub text: String,
    /// The label of the button that goes ahead.
    pub ok: &'static str,
    /// The label of a second button that also goes ahead. Empty for none.
    pub also: &'static str,
    /// The label of the button that says no. Empty for a plain ×.
    pub no: &'static str,
    pub fields: Vec<DialogField>,
    /// The question as a sentence with its fields in it: "Replace {old} with {new}". What stands between ** is strong, and
    /// a new line starts a new row. What the user or the deck wrote comes in through `value` or `words`. Empty for a panel
    /// of macOS and for a message.
    pub ask: &'static str,
    /// What stands in a sentence without being a field.
    pub words: BTreeMap<&'static str, String>,
    /// Stands there while the answer is carried out. Empty when that takes less than half a second.
    pub busy: &'static str,
    /// What an update would change on the slide in view.
    pub marks: Vec<Mark>,
    /// The theme that is there and the one that would take its place.
    pub colors: Vec<ColorRow>,
}

/// The colors of a theme: background, text and accent, then those of the series.
#[derive(Debug, Serialize)]
pub(crate) struct ColorRow {
    pub label: &'static str,
    pub colors: Vec<Rgb>,
}

/// The old and the new number of a shape.
#[derive(Debug, Serialize)]
pub(crate) struct Mark {
    pub shape_id: u32,
    /// Its chart in the rows of the question, from 0.
    pub row: usize,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct DialogField {
    pub key: &'static str,
    /// Empty for a line of text, or "percent" (10 to 400), "color" (as #1A2B3C), "colors" (1 to 12 of them, with commas between),
    /// "choice", "font", "check", "list" (rows to tick), "lines" (rows to read), "save": a
    /// Save panel with `value` as the name and `options` as the file types, which shows the other fields below, or "open":
    /// a panel to choose a file of these types.
    pub kind: &'static str,
    pub label: &'static str,
    pub value: String,
    pub options: Vec<String>,
    /// How often each of `options` is used, in their order. Empty when nobody counted.
    pub counts: Vec<usize>,
    /// The parts of each of `options`, in their order.
    pub rows: Vec<Row>,
    /// Why the value cannot be used. Empty when it can.
    pub why: String,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Row {
    Number(NumberRow),
    Link(LinkRow),
}

/// A chart that is linked to Excel.
#[derive(Debug, Serialize)]
pub(crate) struct LinkRow {
    /// "Slide 3"
    pub place: String,
    /// "budget.xlsx, Data!B3:E7"
    pub from: String,
    pub state: String,
    /// It is not up to date.
    pub needs: bool,
    /// The button of the row, which answers with "choose_cells". Empty for none.
    pub action: &'static str,
}

/// A number that changes, in its sentence.
#[derive(Debug, Default, Serialize)]
pub(crate) struct NumberRow {
    /// "Slide 5"
    pub place: String,
    pub before: String,
    pub old: String,
    pub after: String,
    pub new: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Answer {
    pub id: String,
    /// The second button was pressed.
    #[serde(default)]
    pub is_other: bool,
    /// What was entered, by key.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, with_fake};
    use crate::{convert, export, own_styles, own_themes, sources, texts};
    use cc_charts::sequence::CompiledShape;
    use cc_charts::style::Theme;
    use cc_core::decimals::{number_switches, DecimalMode};
    use cc_datasheet::link::ExcelLink;

    fn all(rows: &[&str]) -> Vec<String> {
        rows.iter().map(ToString::to_string).collect()
    }

    /// Every question, with made-up content.
    fn questions() -> Vec<Dialog> {
        let theme = [("name", "Acme"), ("ground", "#FFFFFF"), ("ink", "#2A1420"), ("accent", "#6E1030"), ("series", "#6E1030, #C4444F, #E0A458"), ("font", "Aptos"), ("font_title", "Georgia")];
        let theme: BTreeMap<String, String> = theme.map(|(key, value)| (key.to_string(), value.to_string())).into();
        let wrong = [("ink", "black"), ("series", "#6E1030, red, #E0A458")].map(|(key, value)| (key.to_string(), value.to_string()));
        let wrong: BTreeMap<String, String> = theme.clone().into_iter().chain(wrong).collect();
        let named = |json: &str| serde_json::from_str::<Theme>(json).unwrap();
        let old = named(r##"{"name":"Acme","ground":"#FFFFFF","ink":"#111111","accent":"#7A3EF0","series":["#7A3EF0","#12263F"]}"##);
        let new = named(r##"{"name":"Acme","ground":"#FFFFFF","ink":"#2A1420","accent":"#6E1030","series":["#6E1030","#C4444F","#E0A458"]}"##);
        let of_the_deck = |app: &_| {
            let host = fake_host(app);
            [host.scale_dialog(), host.text_field_dialog(), host.language_dialog(), host.style_dialog()]
        };
        let sentences = [(5, "Prices rose by 1.5 % in Japan, by less in Europe"), (5, "Backlog of 1,250.5 orders at the end of March"), (8, "Margin of 34.8 % before the new contract with the largest customer was signed")];
        let numbers = sentences.iter().flat_map(|(slide, text)| number_switches(text, DecimalMode::DotToComma).into_iter().map(|n| texts::row(*slide, text, &n))).collect();
        let label = |text: &str| CompiledShape { text: Some(text.into()), ..Default::default() };
        let labels = [(4, "Revenue", "12.5", "12,5"), (4, "Revenue", "14.1", "14,1"), (11, "Costs", "3.4", "3,4")];
        let labels = labels.iter().flat_map(|(slide, title, old, new)| texts::chart_rows(*slide, title, &[label(old)], &[label(new)])).collect();
        let fonts = [vec![("Aptos", 400)], vec![("Aptos", 90), ("Georgia", 20)], vec![("Calibri", 8)]].map(|text| text.into_iter().map(|(font, letters)| (font.into(), letters)).collect());
        let mut questions = Vec::from(with_fake(None, &[], of_the_deck).1);
        questions.extend([
            export::send_question(&[3, 4, 6], ""),
            export::send_question(&[3], " A PDF leaves out hidden slides: 3."),
            texts::font_question(all(&["Aptos", "Calibri", "Georgia"]), &fonts, Some("Three regions drive most of the growth until 2028".into())),
            texts::decimal_question(DecimalMode::DotToComma, numbers, labels),
            texts::decimal_question(DecimalMode::CommaToDot, Vec::new(), Vec::new()),
            sources::tests::three_links(),
            sources::links_question(Vec::new(), Vec::new()),
            sources::question(&["Data!B3:E7", "Pay!A1:C9"].map(|cells| ExcelLink { path: "/Users/ana/Finance/budget.xlsx".into(), cells: cells.into(), name: None, is_turned: false, hash: 0 })),
            own_themes::dialog(&theme, own_themes::ABOUT.into()),
            own_themes::dialog(&wrong, "“black” is not a color. Colors look like #1A2B3C.".into()),
            own_themes::replace_question(old.add(), &new),
            own_styles::replace_question("Soft **{name}**"),
            convert::here_dialog(1),
            convert::here_dialog(3),
        ]);
        questions
    }

    fn keys(sentence: &str) -> Vec<&str> {
        sentence.split('{').skip(1).map(|part| part.split_once('}').unwrap().0).collect()
    }

    /// Those are panels of macOS, and those have no sentence.
    const FOR_FILES: [&str; 5] = ["add_style", "clean_up", "csv", "excel_link", "save_slides"];

    #[test]
    fn a_question_asks_for_each_of_its_fields_in_a_sentence() {
        let questions = questions();
        for Dialog { id, ask, busy, words, fields, .. } in &questions {
            assert_eq!(ask.is_empty(), id.is_empty() || FOR_FILES.contains(id), "{id}");
            for sentence in [ask, busy] {
                assert!(sentence.split("**").count() % 2 == 1, "{id}: a mark is left open in {sentence}");
                for key in keys(sentence) {
                    assert!(words.contains_key(key) || fields.iter().any(|field| field.key == key), "{id}: nobody knows {key}");
                }
            }
            for DialogField { key, kind, options, counts, rows, .. } in fields {
                assert_eq!(*kind == "percent", *key == "percent", "{id}: {key}");
                assert!(counts.is_empty() || counts.len() == options.len(), "{id}: {key}");
                assert_eq!(rows.len(), if ["texts", "charts", "rows"].contains(key) { options.len() } else { 0 }, "{id}: {key}");
            }
            for field in fields.iter().filter(|field| !ask.is_empty() && !["list", "lines"].contains(&field.kind)) {
                assert_eq!(keys(ask).iter().filter(|key| **key == field.key).count(), 1, "{id}: {}", field.key);
            }
        }
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let code = std::fs::read_to_string(file.unwrap().path()).unwrap();
            // Other things have an id too, such as the parts of an axis.
            for id in code.split("#[cfg(test)]").next().unwrap().split("Dialog {\n").skip(1).filter_map(|dialog| dialog.trim_start().strip_prefix("id: \"")).map(|rest| rest.split('"').next().unwrap()) {
                assert!(FOR_FILES.contains(&id) || questions.iter().any(|dialog| dialog.id == id), "{id} was not looked at");
            }
        }
        // For the pictures of the Swift side.
        if let Ok(path) = std::env::var("CC_DIALOGS_JSON") {
            std::fs::write(path, serde_json::to_string_pretty(&questions).unwrap()).unwrap();
        }
    }
}
