//! Diagram styles from a file. They live in the deck they were added to, so that it looks the same on another Mac.

use crate::chart_host::look_note;
use crate::dialog::{Answer, Dialog, DialogField};
use crate::figures::{figures_of, make_of, PLAIN, THEME};
use crate::host::MacPowerPointHost;
use crate::own_themes::{carried, MOST_BYTES};
use crate::{hint, overlay_bridge};
use cc_charts::figure::Make;
use cc_office_com::{HostError, OfficeHost};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The id of the style that new diagrams of a deck get. Not there until somebody chose one for the deck, or put the first
/// diagram into it.
const TAG_STYLE: &str = "CC_FIGURE_STYLE";
/// The styles a deck carries: what stands in their files, by id.
const TAG_STYLES: &str = "CC_FIGURE_STYLES";
/// `ccMakeOwn_1` to `ccMakeOwn_10` in the Theme menu. No more than that are taken from a deck.
pub(crate) const PLACES: usize = 10;

/// No style of ours has an id that starts like this.
fn id_of(make: &Make) -> String {
    format!("own:{}", make.name.trim())
}

/// The styles of a deck that can be used. The rest of it stays out: it can come from anybody.
fn deck_styles(tag: &str) -> Vec<(String, Make)> {
    let read = |(id, style): (String, Value)| Some((id, Make::read(&style.to_string()).ok()?)).filter(|(id, make)| *id == id_of(make));
    carried(tag).unwrap_or_default().into_iter().filter_map(read).take(PLACES).collect()
}

/// Whether the deck has something else under the name of this style.
fn is_another(tag: &str, make: &Make) -> bool {
    carried(tag).unwrap_or_default().get(&id_of(make)).is_some_and(|there| *there != json!(make))
}

/// What the deck has to carry with this style in it. All else stays, also what only a newer version can read.
fn with_style(tag: &str, make: &Make) -> Result<String, HostError> {
    let Some(mut styles) = carried(tag) else {
        return Err(HostError::Unsupported("The diagram styles of this deck were made with a newer version of ConsultingCraft. Update ConsultingCraft to add one.".into()));
    };
    let (deck, id) = (deck_styles(tag), id_of(make));
    let has_place = deck.len() < PLACES || deck.iter().any(|(there, _)| *there == id);
    styles.insert(id, json!(make));
    let tag = json!(styles).to_string();
    if has_place && tag.len() <= MOST_BYTES {
        return Ok(tag);
    }
    Err(HostError::Unsupported("This deck has no room for another diagram style. Give this one the name of a style you no longer need, and it takes its place.".into()))
}

fn read_file(path: &str) -> Result<Make, String> {
    let is_small = fs::metadata(path).is_ok_and(|file| file.len() <= MOST_BYTES as u64);
    let text = is_small.then(|| fs::read_to_string(path).ok()).flatten();
    let make = text.ok_or_else(|| "It is too big, or holds no text.".to_string()).and_then(|json| Make::read(&json));
    let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
    make.map_err(|why| format!("“{name}” cannot be used as a diagram style. {why}"))
}

/// `None` when the style is not here.
fn name_of(style: &str) -> Option<String> {
    match style {
        PLAIN => Some("Plain".into()),
        THEME => Some("Theme's Own".into()),
        _ => make_of(style).map(|make| make.name.trim().into()),
    }
}

#[derive(Default)]
struct Own {
    /// What the deck in front carries, as it was read.
    tag: String,
    deck: Vec<(String, Make)>,
    /// The id of what each place showed when PowerPoint last asked for its name.
    shown: BTreeMap<String, String>,
    /// The style the user was asked about: the deck has another one of its name.
    asked: Option<Make>,
}

thread_local! {
    static OWN: RefCell<Own> = RefCell::default();
}

impl Own {
    /// Takes in what the deck in front carries. Returns whether the menu is another one now.
    fn follow(&mut self, tag: &str) -> bool {
        if self.tag == tag {
            return false;
        }
        self.tag = tag.into();
        let before = std::mem::replace(&mut self.deck, deck_styles(tag));
        before != self.deck
    }

    fn at_place(&self, id: &str) -> Option<&(String, Make)> {
        let place: usize = id.strip_prefix("ccMakeOwn_")?.parse().ok()?;
        self.deck.get(place.checked_sub(1)?)
    }
}

/// The style from a file with this id, if the deck in front carries it.
pub(crate) fn of_deck(style: &str) -> Option<Make> {
    OWN.with_borrow(|own| own.deck.iter().find(|(id, _)| id == style).map(|(_, make)| make.clone()))
}

/// Whether a style stands at this place of the menu.
pub(crate) fn is_shown(id: &str) -> bool {
    OWN.with_borrow(|own| own.at_place(id).is_some())
}

/// Its name, for the menu, where one `&` marks a key and two are the sign.
pub(crate) fn label(id: &str) -> Option<String> {
    OWN.with_borrow_mut(|own| {
        let (style, make) = own.at_place(id)?.clone();
        own.shown.insert(id.into(), style);
        Some(make.name.trim().replace('&', "&&"))
    })
}

/// The style behind a button of the menu: one of ours, or the one the user saw at this place. Another one may stand there
/// by now. `None` for all other buttons.
pub(crate) fn behind(id: &str) -> Option<String> {
    if id.starts_with("ccMakeOwn_") {
        return Some(OWN.with_borrow(|own| own.shown.get(id).cloned()).unwrap_or_default());
    }
    let ours = id.strip_prefix("ccMake_")?;
    ([PLAIN, THEME].contains(&ours) || Make::ours().iter().any(|(id, _)| *id == ours)).then(|| ours.into())
}

pub(crate) fn replace_question(name: &str) -> Dialog {
    Dialog {
        id: "replace_style",
        title: format!("Replace “{name}”?"),
        text: "This deck has another diagram style of this name. Diagrams in it stay as they are until you change them or choose the style again.".into(),
        ok: "Replace",
        ask: "Replace the diagram style **{name}** of this deck?",
        words: [("name", name.to_string())].into(),
        ..Default::default()
    }
}

impl MacPowerPointHost {
    /// Makes the styles of the deck in front known. Asked all the time, so it compares before it works.
    pub(crate) fn follow_styles(&self) {
        let Ok(tag) = self.read_presentation_tag(TAG_STYLES) else { return };
        if OWN.with_borrow_mut(|own| own.follow(&tag.unwrap_or_default())) {
            crate::redraw_ribbon();
        }
    }

    /// The style new diagrams of this deck get. A new deck starts with Theme's Own. One that has diagrams from before
    /// there were styles stays Plain until somebody chooses.
    pub(crate) fn deck_style(&self) -> Result<String, HostError> {
        Ok(match self.read_presentation_tag(TAG_STYLE)? {
            Some(style) => style,
            None if self.has_plain_figure()? => PLAIN.into(),
            None => THEME.into(),
        })
    }

    /// So that one diagram in another style does not change what the next one gets.
    pub(crate) fn keep_style(&self, style: &str) -> Result<(), HostError> {
        match self.read_presentation_tag(TAG_STYLE)? {
            Some(_) => Ok(()),
            None => self.write_presentation_tag(TAG_STYLE, style),
        }
    }

    /// Draws the selected diagrams in a style. With none selected, all of the deck and those still to come.
    pub(crate) fn set_style(&self, style: &str) -> Result<(), HostError> {
        let name = name_of(style).ok_or_else(|| hint("This style is not in the menu any more. Open the menu again."))?;
        // In the slide sorter there is no selection, and the whole deck changes.
        let selected = self.selection_snapshot().map(|snap| figures_of(&snap.shapes, &snap.selected_shape_ids)).unwrap_or_default();
        let only = (!selected.is_empty()).then_some(&selected);
        let (mut changed, mut by_hand) = (0, 0);
        self.edit_step(|| {
            if only.is_none() {
                self.write_presentation_tag(TAG_STYLE, style)?;
            }
            (changed, by_hand) = self.restyle_figures(None, Some(style), only)?;
            Ok(())
        })?;
        crate::take_over::forget_looks();
        crate::note(&look_note(&name, "diagrams", changed, by_hand, only.is_some()));
        Ok(())
    }

    pub(crate) fn style_dialog(&self) -> Dialog {
        Dialog {
            id: "add_style",
            title: "Add Style".into(),
            text: "Choose a .json file. A style sets fills, lines, corners and gaps in the colors of the theme. It cannot add dots, threads or other marks.".into(),
            ok: "Add",
            fields: vec![DialogField { key: "path", kind: "open", options: vec!["json".into()], ..Default::default() }],
            ..Default::default()
        }
    }

    /// Puts the style of a file into the deck, or asks first. No diagram changes.
    pub(crate) fn add_style(&self, answer: &Answer) -> Result<(), HostError> {
        let Some(path) = answer.values.get("path") else { return Ok(()) };
        let make = read_file(path).map_err(HostError::InvalidArgument)?;
        if !is_another(&self.read_presentation_tag(TAG_STYLES)?.unwrap_or_default(), &make) {
            return self.carry_style(&make);
        }
        overlay_bridge::show_dialog(&replace_question(make.name.trim()));
        OWN.with_borrow_mut(|own| own.asked = Some(make));
        Ok(())
    }

    pub(crate) fn replace_style(&self) -> Result<(), HostError> {
        OWN.with_borrow_mut(|own| own.asked.take()).map_or(Ok(()), |make| self.carry_style(&make))
    }

    fn carry_style(&self, make: &Make) -> Result<(), HostError> {
        let tag = with_style(&self.read_presentation_tag(TAG_STYLES)?.unwrap_or_default(), make)?;
        self.edit_step(|| self.write_presentation_tag(TAG_STYLES, &tag))?;
        self.follow_styles();
        crate::note(&format!("“{}” is in the Theme menu now. Choose it there to draw diagrams in it.", make.name.trim()));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::figures::is_here;

    fn json(name: &str) -> String {
        format!(r#"{{"name":"{name}","help":"Soft.","corner":4.5,"gap":2,"roles":{{"part":{{"fill":"own>white@20"}}}}}}"#)
    }

    fn make(name: &str) -> Make {
        Make::read(&json(name)).unwrap()
    }

    /// As it stands in a deck.
    fn tag(names: &[&str]) -> String {
        names.iter().fold(String::new(), |tag, name| with_style(&tag, &make(name)).unwrap())
    }

    /// Brings a deck with these styles to the front. Says whether the menu is another one now.
    pub(crate) fn open_deck(names: &[&str]) -> bool {
        OWN.with_borrow_mut(|own| own.follow(&tag(names)))
    }

    fn names(tag: &str) -> Vec<String> {
        deck_styles(tag).into_iter().map(|(_, make)| make.name).collect()
    }

    #[test]
    fn a_deck_carries_only_the_styles_added_to_it() {
        assert_eq!(make_of("own:Acme"), None);
        assert!(open_deck(&["Zeta", "Acme"]));
        assert_eq!((make_of("own:Acme"), make_of("own:Zeta")), (Some(make("Acme")), Some(make("Zeta"))));
        assert_eq!([label("ccMakeOwn_1"), label("ccMakeOwn_2"), label("ccMakeOwn_3")], [Some("Acme".into()), Some("Zeta".into()), None]);
        assert!(!open_deck(&["Zeta", "Acme"]), "nothing new");
        assert!(open_deck(&["Beta"]));
        assert_eq!((make_of("own:Acme"), make_of("own:Beta")), (None, Some(make("Beta"))), "that of another client stays in the other deck");
        assert!(open_deck(&[]) && !is_shown("ccMakeOwn_1"));
    }

    #[test]
    fn a_broken_style_in_a_deck_is_left_out_and_not_lost() {
        let newer = json("Newer").replace("\"gap\"", "\"glow\":1,\"gap\"");
        let deck = format!(
            r#"{{"own:Newer":{newer},"own:Other":{},"soft_light":{},"own:Plain":{},"own:Many":7,"own:Good":{}}}"#,
            json("Not its name"),
            json("soft_light"),
            json("Plain"),
            json("Good"),
        );
        assert_eq!(names(&deck), ["Good"]);
        let written = with_style(&deck, &make("Acme")).unwrap();
        assert_eq!(names(&written), ["Acme", "Good"]);
        let [before, after] = [&deck, &written].map(|tag| crate::own_themes::carried(tag).unwrap());
        assert!(before.iter().all(|(id, style)| after.get(id) == Some(style)) && after.len() == before.len() + 1, "{written}");
        for strange in ["rubbish", "[1]", &format!("{deck}{}", " ".repeat(MOST_BYTES))] {
            assert!(deck_styles(strange).is_empty());
            let why = crate::reason(&with_style(strange, &make("Acme")).unwrap_err());
            assert!(why.contains("newer version"), "not written over: {why}");
        }
    }

    #[test]
    fn a_second_style_of_one_name_takes_the_place_of_the_first() {
        let first = tag(&["Acme", "Beta"]);
        let mut second = make(" Acme ");
        second.corner = 9.0;
        assert!(!is_another(&first, &make("Acme")), "the same file once more");
        assert!(!is_another(&first, &make("Client")) && !is_another("", &second));
        assert!(is_another(&first, &second), "worth a question");
        assert!(is_another(r#"{"own:Acme":{"from":"a newer version"}}"#, &second), "also when nobody here can read it");
        let now = deck_styles(&with_style(&first, &second).unwrap());
        assert_eq!(now, [("own:Acme".into(), second), ("own:Beta".into(), make("Beta"))]);
    }

    #[test]
    fn a_deck_has_room_for_as_many_styles_as_the_menu() {
        let all: Vec<String> = (10..10 + PLACES).map(|i| format!("Style {i}")).collect();
        let full = tag(&all.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(names(&full), all);
        assert!(with_style(&full, &make("Style 12")).is_ok(), "one of them");
        let why = |tag: &str, make: &Make| crate::reason(&with_style(tag, make).unwrap_err());
        assert_eq!(why(&full, &make("Acme")), "This deck has no room for another diagram style. Give this one the name of a style you no longer need, and it takes its place.");
        let long = "x".repeat(MOST_BYTES - 40);
        assert!(why(&format!(r#"{{"own:Newer":"{long}"}}"#), &make("Acme")).contains("no room"), "it could not be read again");
        let entries: Vec<String> = (10..50).map(|i| format!(r#""own:Style {i}":{}"#, json(&format!("Style {i}")))).collect();
        assert_eq!(deck_styles(&format!("{{{}}}", entries.join(","))).len(), PLACES, "a deck of a stranger");
    }

    #[test]
    fn a_style_from_a_file_never_stands_for_one_of_ours() {
        open_deck(&["soft_light"]);
        assert_eq!(make_of("own:soft_light"), Some(make("soft_light")));
        assert_eq!(make_of("soft_light").unwrap().name, "Soft Light");
        assert_eq!(["plain", "theme", "soft_light", "own:soft_light"].map(name_of), ["Plain", "Theme's Own", "Soft Light", "soft_light"].map(|name| Some(name.into())));
        assert_eq!(["", "own:Gone", "gone"].map(name_of), [None, None, None]);
        assert_eq!((make_of("plain"), is_here("plain")), (None, false), "Plain has no rules");
        assert_eq!((make_of("own:theme"), is_here("own:theme"), is_here("theme")), (None, false, true));
    }

    #[test]
    fn a_click_means_the_style_that_was_shown_even_if_another_deck_came_to_the_front() {
        let id = c"ccMakeOwn_1";
        assert_eq!((behind("ccMakeOwn_1").as_deref(), crate::cc_ppt_ribbon_visible(id.as_ptr())), (Some(""), 0));
        open_deck(&["Größe & Ω 🚀"]);
        let mut units = [0; 80];
        assert_eq!((crate::cc_ppt_ribbon_visible(id.as_ptr()), crate::cc_ppt_ribbon_label(id.as_ptr(), units.as_mut_ptr(), 80)), (1, 13));
        assert_eq!(String::from_utf16_lossy(&units[..13]), "Größe && Ω 🚀", "one & would mark a key");
        open_deck(&["Second"]);
        assert_eq!(behind("ccMakeOwn_1").as_deref(), Some("own:Größe & Ω 🚀"));
        assert_eq!(name_of("own:Größe & Ω 🚀"), None, "so nothing is drawn in the other one");
        assert_eq!(["ccMake_theme", "ccMake_soft_light", "ccMake_plain"].map(behind), ["theme", "soft_light", "plain"].map(|id| Some(id.into())));
        assert_eq!(["ccMake_own:Second", "ccMake_gone", "ccLook_house"].map(behind), [None, None, None]);
    }

    #[test]
    fn a_file_that_is_no_style_is_named_with_the_reason() {
        let dir = std::env::temp_dir().join(format!("cc-styles-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let read = |text: &str| {
            let path = dir.join("acme.json");
            fs::write(&path, text).unwrap();
            read_file(path.to_str().unwrap())
        };
        assert_eq!(read(&json("Acme")), Ok(make("Acme")));
        for (text, why) in [
            (json("Acme").replace("part", "prat"), "“acme.json” cannot be used as a diagram style. “prat” is not a word for diagram styles. Check how it is written. Look at line 1."),
            (json("Soft Light"), "“acme.json” cannot be used as a diagram style. “Soft Light” is the name of a style that is built in. Choose another name."),
            (json("Acme") + &" ".repeat(MOST_BYTES), "“acme.json” cannot be used as a diagram style. It is too big, or holds no text."),
        ] {
            assert_eq!(read(&text), Err(why.into()));
        }
        fs::remove_dir_all(&dir).unwrap();
        assert!(read_file(dir.join("gone.json").to_str().unwrap()).unwrap_err().starts_with("“gone.json” cannot be used"));
    }
}
