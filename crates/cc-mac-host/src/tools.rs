//! The search. It knows every control of our tab from the ribbon file itself, so none can be forgotten.

use crate::arrange::RibbonState;
use crate::steps::{self, Step};
use crate::{about, own_styles, own_themes, ribbon_enabled, RIBBON_STATE};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::LazyLock;

/// All that goes with ⌃⌘: the key, its name, and the control of the ribbon that it clicks. Without one it stands for that
/// word in the row over the selection. ⌃⌘F, ⌃⌘Q, ⌃⌘D and ⌃⌘Space are those of macOS.
const KEYS: &[(&str, &str, Option<&str>)] = &[
    ("P", "Smart Painter", Some("ccBtnSmartPainter")),
    ("K", "Search", Some("ccBtnHelp")),
    ("C", "Stacked Column", Some("ccBtnChartStackedCol")),
    ("W", "Slide Workbook", Some("ccBtnOpenDatasheet")),
    ("G", "Growth Arrow", Some("ccBtnDecoCagr")),
    ("B", "Smart Table", Some("ccBtnSmartTable")),
    ("S", "Same Size", Some("ccBtnTabSameSize")),
    ("L", "Align Left", Some("ccBtnAlignLeft")),
    ("U", "Align Top", Some("ccBtnAlignTop")),
    ("H", "Even Gaps", Some("ccBtnDistributeH")),
    ("X", "Swap Objects", Some("ccBtnTabSwap")),
    ("1–8", "Colors", None),
    ("N", "Labels", None),
    ("Y", "Layout", None),
    ("T", "Text", None),
    ("A", "Add", None),
];

/// PowerPoint's own controls that have no name in the ribbon file: their name and what else people call them.
const OF_POWERPOINT: &[(&str, &str, &str)] = &[
    ("SlideNewGallery", "New Slide", "page"),
    ("Paste", "Paste", "clipboard"),
    ("FormatPainter", "Format Painter", "copy brush"),
    ("TextBoxInsert", "Text Box", "textbox write"),
    ("ShapeRoundedRectangle", "Rounded Rectangle", "box"),
    ("ShapeElbowConnector", "Elbow Connector", "line connect"),
    ("ShapeStraightConnectorArrow", "Arrow", "line"),
    ("ShapeStraightConnector", "Line", "straight"),
    ("Font", "Font", "typeface"),
    ("FontSize", "Font Size", "text letters"),
    ("BulletsGallery", "Bullets", "points list"),
    ("Bold", "Bold", "fat"),
    ("Italic", "Italic", "cursive slanted"),
    ("Underline", "Underline", ""),
    ("Subscript", "Subscript", "index below"),
    ("Superscript", "Superscript", "power raised"),
    ("TextAlignGallery", "Text Position", "vertical middle bottom align"),
    ("NumberingGallery", "Numbering", "numbered list"),
    ("AlignLeft", "Text Left", "align"),
    ("AlignCenter", "Text Center", "align middle"),
    ("AlignRight", "Text Right", "align"),
    ("IndentDecrease", "Less Indent", "outdent decrease"),
    ("IndentIncrease", "More Indent", "increase"),
    ("LineSpacingGalleryPowerPoint", "Line Spacing", "leading"),
    ("ParagraphDialog", "Paragraph", "spacing"),
    ("ObjectBringForwardMenu", "Bring Forward", "front layer above order"),
    ("ObjectSendBackwardMenu", "Send Backward", "behind layer below order"),
    ("ShapeHeight", "Height", "tall"),
    ("ShapeWidth", "Width", "wide"),
    ("SelectionPane", "Selection Pane", "objects names hide layers"),
    ("ShapeFillColorPicker", "Fill Color", "shape background"),
    ("ShapeOutlineColorPicker", "Outline Color", "shape border"),
    ("FontColorPicker", "Font Color", "text"),
];

/// What the pane behind the Library button holds. The ribbon file has only that button, so these stand here, written as
/// the ribbon file would have them.
const OF_THE_PANE: &str = r#"<menu label="Slide Layouts">
<button id="ccBtnTitleSlide" label="Title Slide" supertip="The first slide of the deck. The title you type there shows up in the trackers and wherever else the presentation title is used."/>
<button id="ccBtnSlideTable" label="Table" supertip="A new slide with a table of topics, ready to fill in."/>
<button id="ccBtnSlideChart" label="One Chart" supertip="A new slide with a title and one large chart."/>
<button id="ccBtnSlideChartTakeaway" label="Chart and Takeaway" supertip="A new slide with a chart, and the main number beside it."/>
<button id="ccBtnSlideTwoColumns" label="Two Columns" supertip="A new slide with two text boxes side by side."/>
<button id="ccBtnSlideThreeColumns" label="Three Columns" supertip="A new slide with three text boxes side by side."/>
<button id="ccBtnSlideTwoCharts" label="Two Charts" supertip="A new slide with two charts side by side."/>
<button id="ccBtnSlideFourCharts" label="Four Charts" supertip="A new slide with four small charts."/>
<button id="ccBtnSlideFromTo" label="From – To" supertip="A new slide that shows how things are today and how they should be."/>
<button id="ccBtnSlideSummary" label="Summary" supertip="A new slide with your three main points, each with a line of proof."/>
<button id="ccBtnAllLayouts" label="All Layouts…" supertip="Open the Library with every ready-made slide."/>
</menu>
<menu label="Library">
<button id="ccBtnLibraryIcons" label="Icons" supertip="Open the icons of the Library."/>
<button id="ccBtnLibraryPictures" label="Pictures" enabled="false"/>
<button id="ccBtnListOfPictures" label="List of Pictures" enabled="false"/>
</menu>
"#;

/// What people call a control, or a menu with all that is in it, when they do not know its name.
const WORDS: &[(&str, &str)] = &[
    ("ccBtnAgendaSlide", "table contents toc overview"),
    ("ccBtnSectionChapter", "chapter divider separator"),
    ("ccBtnSectionSub", "subsection subchapter chapter"),
    ("ccBtnSectionUp", "chapter level"),
    ("ccBtnSectionDown", "subsection chapter level"),
    ("ccBtnStoryline", "outline ghost deck story structure"),
    ("ccBtnTitleSlide", "cover front first"),
    ("ccBtnSlideFromTo", "before after today tomorrow comparison"),
    ("ccBtnSlideSummary", "executive key messages"),
    ("ccBtnAllLayouts", "library ready-made templates"),
    ("ccBtnPartTitle", "headline action"),
    ("ccBtnPartSubtitle", "subtitle"),
    ("ccBtnPartTracker", "breadcrumb navigation"),
    ("ccBtnPartSticker", "stamp draft preliminary confidential backup"),
    ("ccBtnPartHeading", "chart title unit"),
    ("ccBtnPartCallout", "bubble speech note"),
    ("ccBtnPartMarker", "numbered bullet"),
    ("ccBtnPartFrame", "border dashed highlight"),
    ("ccBtnPartOval", "ellipse circle around"),
    ("ccBtnPartTakeawayBox", "so what conclusion bottom message"),
    ("ccBtnPartTakeawayColumn", "so what conclusion points"),
    ("ccBtnPartSource", "footnote reference footer"),
    ("ccBtnLibrary", "template reuse slides"),
    ("ccBtnLibraryIcons", "pictogram clipart"),
    ("ccMenuTabCharts", "graph plot diagram"),
    ("ccBtnChartStackedCol", "chart graph vertical"),
    ("ccBtnChartStackedBar", "horizontal"),
    ("ccBtnChartStacked100Col", "percent percentage share"),
    ("ccBtnChartStacked100Bar", "percent percentage share horizontal"),
    ("ccBtnChartClusteredCol", "grouped side"),
    ("ccBtnChartClusteredBar", "grouped side horizontal"),
    ("ccBtnChartLine", "trend curve time"),
    ("ccBtnChartLineCombo", "combination column"),
    ("ccBtnChartArea", "mountain"),
    ("ccBtnChartWaterfall", "bridge walk build"),
    ("ccBtnChartMekko", "mekko market map mosaic"),
    ("ccBtnChartPie", "circle share"),
    ("ccBtnChartDoughnut", "donut ring share"),
    ("ccBtnChartScatter", "xy dots points correlation"),
    ("ccBtnChartBubble", "xy portfolio"),
    ("ccBtnChartGantt", "project plan timeline schedule milestones"),
    ("ccBtnChartMap", "world country region geography choropleth tiles"),
    ("ccBtnHighlight", "emphasize focus stand out grey"),
    ("ccBtnDecoCagr", "rate year annual percent"),
    ("ccBtnDecoDiff", "delta change variance gap total"),
    ("ccBtnDecoSeriesDiff", "delta change variance"),
    ("ccBtnDecoValueLine", "target average benchmark goal mean threshold"),
    ("ccBtnDecoBracket", "sum group"),
    ("ccBtnDecoSeriesBracket", "sum group subtotal"),
    ("ccBtnDecoAxisBreak", "cut scale"),
    ("ccBtnAxisValue", "scale"),
    ("ccBtnAxisLegend", "key"),
    ("ccBtnAxisLargest", "scale maximum"),
    ("ccBtnAxisSmallest", "scale minimum"),
    ("ccBtnAxisStep", "scale interval"),
    ("ccBtnAxisAutomatic", "reset"),
    ("ccBtnAxisSameScale", "match charts"),
    ("ccMenuTabDiagrams", "figure smartart"),
    ("ccBtnDiagramWheel", "circle ring segments"),
    ("ccBtnDiagramLoop", "cycle circular flywheel"),
    ("ccBtnDiagramHub", "spoke center network"),
    ("ccBtnDiagramCogs", "gears wheels machine"),
    ("ccBtnDiagramRoute", "roadmap timeline journey milestones path"),
    ("ccBtnDiagramStreams", "funnel flow merge"),
    ("ccBtnDiagramCards", "tiles boxes"),
    ("ccBtnDiagramRibbons", "banner list"),
    ("ccBtnDiagramBoard", "strategy house objectives okr"),
    ("ccBtnDiagramLayers", "pyramid stack triangle"),
    ("ccBtnDiagramCluster", "hexagon hexagons"),
    ("ccBtnDiagramJigsaw", "puzzle pieces"),
    ("ccBtnDiagramOverlaps", "venn circles intersection"),
    ("ccBtnDiagramMeters", "gauge speedometer kpi progress"),
    ("ccBtnSmartText", "column"),
    ("ccBtnPentagon", "chevron process step flow"),
    ("ccBtnSmartConnector", "connect line arrow shapes"),
    ("ccBtnHarveyBall", "rating moon score"),
    ("ccBtnCheckbox", "tick mark cross"),
    ("ccMenuLine", "border outline thickness weight"),
    ("ccLineDashed", "dotted"),
    ("ccLineNone", "remove"),
    ("ccBtnSmartTable", "grid rows columns"),
    ("ccBtnDataLinks", "update refresh excel remove delete unlink"),
    ("ccBtnOpenDatasheet", "data sheet edit numbers values"),
    ("ccBtnNewExcelLink", "connect"),
    ("ccBtnExternalData", "csv import file"),
    ("ccBtnLinkedSlide", "reuse master"),
    ("ccBtnTextField", "date file name path case code"),
    ("ccMenuSymbol", "character sign"),
    ("ccBtnSymbol", "emoji character special"),
    ("ccBtnTabSameWidth", "equal wide resize"),
    ("ccBtnTabSameHeight", "equal tall resize"),
    ("ccBtnTabSameSize", "equal identical resize width height"),
    ("ccBtnDistributeH", "even equal gaps spacing"),
    ("ccBtnDistributeV", "even equal gaps spacing"),
    ("ccBtnFitText", "shrink overflow smaller"),
    ("ccBtnTabSwap", "exchange switch trade places"),
    ("ccBtnScale", "resize bigger larger smaller enlarge"),
    ("ccBtnSmartPainter", "copy format style brush"),
    ("ccMenuTheme", "design palette colors style"),
    ("ccBtnNewTheme", "own custom brand corporate"),
    ("ccBtnCleanUp", "anonymize remove notes comments metadata"),
    ("ccBtnCheck", "quality review mistakes claims pharma mlr"),
    ("ccBtnCite", "citations bibliography zotero claims table"),
    ("ccBtnCiteAdd", "reference superscript zotero"),
    ("ccBtnDecimal", "comma point separator number format"),
    ("ccBtnLanguage", "spelling proofing spellcheck english german"),
    ("ccBtnReplaceFont", "change typeface"),
    ("ccBtnSendSlides", "email mail share attach"),
    ("ccBtnCopyForThinkCell", "numbers colleague"),
    ("ccBtnConvertChart", "think-cell convert"),
    ("ccBtnConvertSlide", "think-cell convert"),
    ("ccBtnConvertDeck", "think-cell convert"),
    ("ccBtnSaveSlides", "export pdf extract"),
    ("ccBtnVideo", "movie watch"),
    ("ccBtnHelp", "search how keys keyboard shortcuts manual"),
    ("ccBtnTips", "hints show again"),
    ("ccBtnAbout", "version license error consultingcraft"),
    ("ccBtnToggleOverlay", "canvas tools hide switch turn"),
];

/// They say how something is asked, not what. Missing in a tool they count for little.
const SMALL: &[&str] = &[
    "a", "an", "the", "to", "of", "and", "or", "in", "on", "for", "with", "i", "me", "my", "is", "it", "all", "how", "do", "does", "can", "where", "want", "need", "show", "add", "make", "set", "put", "insert",
    "create", "get", "use", "new", "change",
];

/// `(tag, attributes)` of every element in the ribbon file. The end of one is a tag with a slash.
pub(crate) fn ribbon() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    elements_of(include_str!("../../../macos/ribbon/customUI14.xml"))
}

fn elements_of(xml: &'static str) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    xml.split('<')
        .filter_map(|chunk| {
            let (name, rest) = chunk.split_once(char::is_whitespace)?;
            let parts: Vec<&str> = rest.split('"').collect();
            let attrs = parts.chunks_exact(2).map(|pair| (pair[0].trim().trim_end_matches('=').trim(), pair[1])).collect();
            Some((name, attrs))
        })
        .collect()
}

pub(crate) fn attr<'a>(attrs: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

#[derive(Debug, Clone)]
struct Tool {
    id: &'static str,
    /// Empty when only the open deck knows it.
    name: String,
    says: String,
    /// The menu or the group of the tab it stands in.
    group: &'static str,
    is_ready: bool,
    names: Vec<String>,
    words: Vec<String>,
    places: Vec<String>,
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

fn also(id: &str) -> &'static str {
    WORDS.iter().find(|(known, _)| *known == id).map_or("", |(_, words)| words)
}

/// Everything on our tab that can be clicked, in its order.
static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let mut tools = Vec::new();
    // What is open around an element: its name and what else people call it.
    let mut around: Vec<(&'static str, &'static str)> = Vec::new();
    let elements = ribbon();
    let is_tab = |(tag, attrs): &&(&str, Vec<_>)| *tag == "tab" && attr(attrs, "id") == Some("ccTabMain");
    let tab = elements.iter().skip_while(|element| !is_tab(element)).skip(1).take_while(|(tag, _)| !tag.starts_with("/tab"));
    // What the pane holds stands where its button is.
    let pane = elements_of(OF_THE_PANE);
    let with_pane = tab.flat_map(|element| {
        let is_button = attr(&element.1, "id") == Some("ccBtnLibrary");
        std::iter::once(element).chain(pane.iter().filter(move |_| is_button))
    });
    for (tag, attrs) in with_pane {
        let of = |key| attr(attrs, key);
        let id = of("id").or(of("idMso")).unwrap_or_default();
        match *tag {
            tag if tag.starts_with('/') => drop(around.pop()),
            "group" | "menu" | "splitButton" | "box" => around.push((of("label").unwrap_or_default(), also(id))),
            "menuSeparator" => {
                if let (Some(title), Some(last)) = (of("title"), around.last_mut()) {
                    *last = (title, last.1);
                }
            }
            "button" | "toggleButton" | "control" => {
                let own = OF_POWERPOINT.iter().find(|(known, ..)| *known == id);
                let name = of("label").or(own.map(|own| own.1)).unwrap_or_default().trim_end_matches(['…', '▾', ' ']);
                let is_ready = of("enabled") != Some("false");
                let says = match (is_ready, of("supertip")) {
                    (false, _) => "Not ready yet.",
                    (_, Some(tip)) => tip.split_inclusive(". ").next().unwrap_or_default().trim_end(),
                    _ => "PowerPoint’s own.",
                };
                tools.push(Tool {
                    id,
                    name: name.split_whitespace().collect::<Vec<_>>().join(" "),
                    says: says.into(),
                    group: around.iter().rev().map(|(name, _)| *name).find(|name| !name.is_empty()).unwrap_or_default(),
                    is_ready,
                    names: words_of(name),
                    words: words_of(own.map_or(also(id), |own| own.2)),
                    places: around.iter().flat_map(|(name, words)| [words_of(name), words_of(words)]).flatten().collect(),
                });
            }
            _ => {}
        }
    }
    tools
});

fn key_of(id: &str) -> Option<&'static str> {
    KEYS.iter().find(|(_, _, tool)| *tool == Some(id)).map(|(key, ..)| *key)
}

/// Whether both are the same but for one letter: another one, one too many, one too few, or two that changed places.
/// The word may go on after what was typed.
fn is_one_letter_off(typed: &[u8], word: &[u8]) -> bool {
    let same = typed.iter().zip(word).take_while(|(a, b)| a == b).count();
    let (typed, word) = (&typed[same..], &word[same..]);
    let (next, following) = (typed.get(1..).unwrap_or_default(), word.get(1..).unwrap_or_default());
    let has_swapped = || typed.len() > 1 && word.len() > 1 && [typed[1], typed[0]] == word[..2] && word[2..].starts_with(&typed[2..]);
    following.starts_with(next) || word.starts_with(next) || following.starts_with(typed) || has_swapped()
}

impl Tool {
    /// How far one typed word is from this tool, 0 for its name. `None` when it has nothing to do with it.
    fn distance(&self, typed: &str) -> Option<u32> {
        let begins = |words: &[String]| words.iter().any(|word| word.starts_with(typed));
        // What is used all day is known by all its names.
        let other = if key_of(self.id).is_some() { 0 } else { 1 };
        if begins(&self.names) {
            // There are many symbols, with names like Left and Average.
            Some(if self.id.starts_with("ccSym_") { 3 } else { 0 })
        } else if begins(&self.words) {
            Some(other)
        } else {
            begins(&self.places).then_some(2)
        }
    }

    fn has_nearly(&self, typed: &str) -> bool {
        // Short words are too close to each other.
        typed.len() > 3 && self.names.iter().chain(&self.words).any(|word| is_one_letter_off(typed.as_bytes(), word.as_bytes()))
    }

    /// The best has the lowest. `None` when none of the words that say something fits. Those in `unknown` may have a
    /// wrong letter.
    fn rank(&self, typed: &[String], unknown: &[String]) -> Option<(u32, bool, bool, usize)> {
        let is_small = |word: &String| SMALL.contains(&word.as_str());
        let all_small = typed.iter().all(is_small);
        let (mut sum, mut fits) = (0, false);
        for word in typed {
            let distance = self.distance(word).or_else(|| (unknown.contains(word) && self.has_nearly(word)).then_some(4));
            fits |= distance.is_some() && (all_small || !is_small(word));
            let missing = if is_small(word) { 1 } else { 10 };
            sum += distance.unwrap_or(missing).min(missing);
        }
        let untyped = self.names.iter().filter(|name| !typed.iter().any(|word| name.starts_with(word.as_str()))).count();
        fits.then_some((sum, !self.is_ready, key_of(self.id).is_none(), untyped))
    }
}

/// The tools as they are now, with the themes and styles of the open deck.
fn tools() -> impl Iterator<Item = Cow<'static, Tool>> {
    TOOLS.iter().filter_map(|tool| {
        if !tool.name.is_empty() {
            return Some(Cow::Borrowed(tool));
        }
        let name = own_themes::label(tool.id).or_else(|| own_styles::label(tool.id))?.replace("&&", "&");
        Some(Cow::Owned(Tool { names: words_of(&name), name, ..tool.clone() }))
    })
}

#[derive(Debug, PartialEq, Serialize)]
struct Found {
    id: &'static str,
    name: String,
    says: String,
    group: &'static str,
    key: Option<&'static str>,
}

fn found(tool: &Tool) -> Found {
    Found { id: tool.id, name: tool.name.clone(), says: tool.says.clone(), group: tool.group, key: key_of(tool.id) }
}

/// There is room for so many.
const MOST: usize = 8;
/// Nobody asks for a tool with more words.
const MOST_WORDS: usize = 12;

fn find(text: &str) -> Vec<Found> {
    let mut typed = words_of(text);
    typed.truncate(MOST_WORDS);
    let unknown: Vec<String> = typed.iter().filter(|word| tools().all(|tool| tool.distance(word).is_none())).cloned().collect();
    let mut finds: Vec<_> = tools().filter_map(|tool| Some((tool.rank(&typed, &unknown)?, tool))).collect();
    finds.sort_by_key(|(rank, _)| *rank);
    finds.iter().take(MOST).map(|(_, tool)| found(tool)).collect()
}

/// What works because of what is selected, and then what is used all day.
fn fitting(state: Option<RibbonState>) -> Vec<Found> {
    let is_on = |tool: &Tool| tool.is_ready && ribbon_enabled(tool.id, state);
    let fits = |tool: &Tool| state.is_some() && !ribbon_enabled(tool.id, Some(RibbonState::default()));
    let mut finds: Vec<_> = tools().filter(|tool| is_on(tool) && (fits(tool) || key_of(tool.id).is_some())).collect();
    finds.sort_by_key(|tool| (!fits(tool), key_of(tool.id).is_none()));
    finds.iter().take(MOST).map(|tool| found(tool)).collect()
}

/// PowerPoint's own control with this id: its name and where it stands.
pub(crate) fn of_powerpoint(id: &str) -> Option<(&'static str, &'static str)> {
    TOOLS.iter().find(|tool| tool.id == id && !id.starts_with("cc")).map(|tool| (tool.name.as_str(), tool.group))
}

/// The name of the tool with this id.
pub(crate) fn name(id: &str) -> Option<&'static str> {
    TOOLS.iter().find(|tool| tool.id == id).map(|tool| tool.name.as_str())
}

/// The name of a tool that comes later.
pub(crate) fn not_ready(id: &str) -> Option<&'static str> {
    TOOLS.iter().find(|tool| tool.id == id && !tool.is_ready).map(|tool| tool.name.as_str())
}

/// What the column at the side asks: `{"find": "growth arrow"}` `"keys"` or
/// `"about"`.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Question {
    Find(String),
    Keys,
    About,
}

#[derive(Serialize)]
struct Key {
    key: &'static str,
    name: &'static str,
    tool: Option<&'static str>,
}

#[derive(Serialize)]
struct Finds {
    /// The step that waits. Only when nothing was typed.
    step: Option<Step>,
    tools: Vec<Found>,
}

pub(crate) fn answer(question: &Question) -> serde_json::Result<String> {
    match question {
        Question::Find(text) if text.trim().is_empty() => serde_json::to_string(&Finds { step: steps::offered(), tools: fitting(RIBBON_STATE.get()) }),
        Question::Find(text) => serde_json::to_string(&Finds { step: None, tools: find(text) }),
        Question::About => serde_json::to_string(&about::about()),
        Question::Keys => serde_json::to_string(&KEYS.iter().map(|(key, name, tool)| Key { key, name, tool: *tool }).collect::<Vec<_>>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, fake_refuses, fake_says, times, with_fake};
    use crate::dialog::Answer;
    use crate::overlay_bridge::tests::{look, NOTES};
    use crate::{answer_dialog, run_ribbon_action};
    use serde_json::{json, Value};
    use std::collections::BTreeSet;
    use std::time::{Duration, Instant};

    /// Every element of our tab with an id, read without the list.
    fn tab() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
        let xml = include_str!("../../../macos/ribbon/customUI14.xml");
        let tab = xml.split_once("<tab id=\"ccTabMain\"").unwrap().1.split_once("</tab>").unwrap().0;
        let of = |element: &'static str, key: &str| Some(element.split_once(&format!(" {key}=\""))?.1.split('"').next().unwrap());
        let elements = [tab, OF_THE_PANE].into_iter().flat_map(|xml| xml.split('<').skip(1)).filter(|element| !element.starts_with('/'));
        elements.filter_map(|element| Some((element.split_whitespace().next()?, of(element, "id").or(of(element, "idMso"))?, of(element, "label")))).collect()
    }

    fn ids(text: &str) -> Vec<&'static str> {
        find(text).iter().map(|found| found.id).collect()
    }

    fn run(id: &str) -> Vec<String> {
        NOTES.take();
        answer_dialog(&serde_json::from_value::<Answer>(json!({ "id": "tool", "values": { "tool": id } })).unwrap());
        NOTES.take()
    }

    #[test]
    fn every_control_of_the_tab_can_be_found() {
        let mut count = 0;
        for (tag, id, label) in tab() {
            if ["button", "toggleButton", "control"].contains(&tag) {
                count += 1;
                let of_a_file = id.starts_with("ccLookOwn_") || id.starts_with("ccMakeOwn_");
                let name = label.or(OF_POWERPOINT.iter().find(|(known, ..)| *known == id).map(|own| own.1));
                assert!(name.is_some() != of_a_file, "{id} has no name");
                if let Some(name) = name {
                    assert!(ids(name).contains(&id), "{name:?} does not find {id}: {:?}", ids(name));
                }
            } else if let Some(label) = label {
                assert!(!ids(label).is_empty(), "nothing of {label}");
            }
        }
        assert_eq!(count, TOOLS.len());
        assert!(count > 200, "only {count} controls found, the reader is broken");
        let known: BTreeSet<&str> = tab().iter().map(|(_, id, _)| *id).collect();
        for id in KEYS.iter().filter_map(|(_, _, id)| id.as_ref()).chain(OF_POWERPOINT.iter().map(|(id, ..)| id)).chain(WORDS.iter().map(|(id, _)| id)) {
            assert!(known.contains(id), "{id} is not in the tab any more");
        }
    }

    /// The pane behind the Library button holds them. They are not in the ribbon file, and must be found all the same,
    /// by the names that the pane shows.
    #[test]
    fn what_the_pane_holds_can_be_found() {
        let pane = include_str!("../../../macos/OverlayUI/Sources/CCOverlayUI/LibraryPane.swift");
        let layouts: Vec<(&str, &str)> = pane
            .split("PaneLayout(action: \"")
            .skip(1)
            .filter_map(|rest| Some((rest.split('"').next()?, rest.split("name: \"").nth(1)?.split('"').next()?)))
            .collect();
        assert_eq!(layouts.len(), 10);
        let others = [("ccBtnAllLayouts", "All Layouts"), ("ccBtnLibraryIcons", "Icons"), ("ccBtnLibraryPictures", "Pictures"), ("ccBtnListOfPictures", "List of Pictures")];
        for (id, shown) in layouts.into_iter().chain(others) {
            assert_eq!(name(id), Some(shown));
            assert!(ids(shown).contains(&id), "{shown:?} does not find {id}: {:?}", ids(shown));
            assert!(run_ribbon_action(id), "{id} does nothing");
        }
    }

    #[test]
    fn what_people_type_finds_what_they_mean() {
        let table = [
            ("bar graph", "ccBtnChartStackedBar"), ("gant", "ccBtnChartGantt"), ("difference", "ccBtnDecoDiff"), ("delete link", "ccBtnDataLinks"),
            ("make same size", "ccBtnTabSameSize"), ("how do I add a growth arrow", "ccBtnDecoCagr"), ("cagr", "ccBtnDecoCagr"), ("GROWTH", "ccBtnDecoCagr"),
            ("chart", "ccBtnChartStackedCol"), ("column chart", "ccBtnChartStackedCol"), ("insert a graph", "ccBtnChartStackedCol"), ("100%", "ccBtnChartStacked100Col"),
            ("waterfall bridge", "ccBtnChartWaterfall"), ("bridge", "ccBtnChartWaterfall"), ("watrefall", "ccBtnChartWaterfall"), ("mekko", "ccBtnChartMekko"),
            ("donut", "ccBtnChartDoughnut"), ("pie chart", "ccBtnChartPie"), ("trend", "ccBtnChartLine"), ("project plan", "ccBtnChartGantt"), ("xy", "ccBtnChartScatter"),
            ("table", "ccBtnSmartTable"), ("text box", "TextBoxInsert"), ("process", "ccBtnPentagon"), ("harvey", "ccBtnHarveyBall"), ("tick", "ccBtnCheckbox"),
            ("agenda", "ccBtnAgendaSlide"), ("table of contents", "ccBtnAgendaSlide"), ("cover", "ccBtnTitleSlide"), ("chapter", "ccBtnSectionChapter"), ("breadcrumb", "ccBtnPartTracker"),
            ("draft stamp", "ccBtnPartSticker"), ("footnote", "ccBtnPartSource"), ("so what", "ccBtnPartTakeawayBox"), ("before after", "ccBtnSlideFromTo"),
            ("timeline", "ccBtnChartGantt"), ("roadmap", "ccBtnDiagramRoute"), ("venn", "ccBtnDiagramOverlaps"), ("pyramid", "ccBtnDiagramLayers"), ("funnel", "ccBtnDiagramStreams"),
            ("puzzle", "ccBtnDiagramJigsaw"), ("gears", "ccBtnDiagramCogs"), ("flywheel", "ccBtnDiagramLoop"), ("kpi", "ccBtnDiagramMeters"), ("hexagon", "ccBtnDiagramCluster"),
            ("target line", "ccBtnDecoValueLine"), ("average", "ccBtnDecoValueLine"), ("axis", "ccBtnDecoAxisBreak"), ("value axis", "ccBtnAxisValue"), ("legend", "ccBtnAxisLegend"), ("maximum", "ccBtnAxisLargest"), ("minimum", "ccBtnAxisSmallest"), ("thousands", "ccBtnAxisUnit3"), ("same scale", "ccBtnAxisSameScale"), ("stand out", "ccBtnHighlight"),
            ("excel", "ccBtnNewExcelLink"), ("edit numbers", "ccBtnOpenDatasheet"), ("workbook", "ccBtnOpenDatasheet"), ("csv", "ccBtnExternalData"), ("refresh", "ccBtnDataLinks"),
            ("algin left", "ccBtnAlignLeft"), ("left", "ccBtnAlignLeft"), ("align right", "ccBtnAlignRight"), ("even gaps", "ccBtnDistributeH"), ("swap", "ccBtnTabSwap"), ("bigger", "ccBtnScale"),
            ("copy format", "ccBtnSmartPainter"), ("corporate theme", "ccBtnNewTheme"), ("comma", "ccBtnDecimal"), ("spelling", "ccBtnLanguage"), ("replace font", "ccBtnReplaceFont"),
            ("think-cell", "ccBtnCopyForThinkCell"), ("colleague", "ccBtnCopyForThinkCell"),
            ("email", "ccBtnSendSlides"), ("pdf", "ccBtnSaveSlides"), ("anonymize", "ccBtnCleanUp"), ("remove notes", "ccBtnCleanUp"), ("shortcuts", "ccBtnHelp"), ("version", "ccBtnHostStatus"),
            ("check deck", "ccBtnCheck"), ("references", "ccBtnCite"), ("add citation", "ccBtnCiteAdd"), ("zotero", "ccBtnCite"),
            ("euro", "ccSym_20AC"), ("dotted", "ccLineDashed"), ("border", "ccBtnPartFrame"), ("bold", "Bold"), ("bullet points", "BulletsGallery"), ("send to back", "ObjectSendBackwardMenu"),
        ];
        let wrong: Vec<_> = table.iter().filter(|(typed, id)| ids(typed).first() != Some(id)).map(|(typed, id)| format!("{typed}: {id}, but {:?}", ids(typed))).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Other tools have to do with these too.
        for typed in ["copy", "numbers"] {
            assert!(ids(typed).contains(&"ccBtnCopyForThinkCell"), "{typed}: {:?}", ids(typed));
        }
        assert!(table.len() >= 60);
        assert!(ids("key").contains(&"ccBtnAxisLegend"), "what a legend is also called");
    }

    #[test]
    fn the_search_takes_whatever_is_typed() {
        let long = ["a", "arrow ", "ñ", "align left "].map(|text| text.repeat(300));
        for text in ["", " ", "ñ", "🙂", "\0", "\"}{", "%", "Ⅷ", "the", "to be or not to be", "zzzz", "\u{202e}worra"].into_iter().chain(long.iter().map(String::as_str)) {
            let found = find(text);
            assert!(found.len() <= MOST);
            assert_eq!(found, find(text), "{text}: another order");
        }
        assert_eq!([find("ñ").len(), find("🙂").len(), find("zzzz").len()], [0; 3]);
        assert_eq!(ids("  growth\tARROW, please"), ids("growth arrow please"));
        // The first one reads the ribbon. The best of some runs, as this Mac may be busy.
        let took = (0..20).map(|_| {
            let start = Instant::now();
            find("how do I add a growht arrow to all of the colums");
            start.elapsed()
        });
        assert!(took.min().unwrap() < Duration::from_millis(5));
    }

    #[test]
    fn a_find_says_what_it_is_and_where_it_stands() {
        let answer = |text: &str| serde_json::from_str::<Value>(&answer(&serde_json::from_value(json!({ "find": text })).unwrap()).unwrap()).unwrap();
        let growth = answer("growth");
        assert_eq!(growth["step"], Value::Null);
        assert_eq!(growth["tools"][0], json!({ "id": "ccBtnDecoCagr", "name": "Growth Arrow (CAGR)", "says": "Show the average yearly growth between two columns.", "group": "Add to Chart", "key": "G" }));
        let line = &answer("dashed")["tools"][0];
        assert_eq!([&line["name"], &line["group"], &line["key"]], [&json!("Dashed"), &json!("Line Style"), &Value::Null], "the name alone would say little");
        assert_eq!(answer("training")["tools"][0]["says"], "Not ready yet.");
        assert_eq!(answer("bold")["tools"][0]["says"], "PowerPoint’s own.");
        assert_eq!(ids("bold"), ["Bold"], "a word we know has no wrong letter");
        for tool in TOOLS.iter().filter(|tool| !tool.name.is_empty()) {
            assert!(tool.says.ends_with('.') && !tool.group.is_empty(), "{tool:?}");
        }
    }

    #[test]
    fn with_nothing_typed_the_step_comes_first_and_then_what_fits() {
        let ids = |state| fitting(state).iter().map(|found| found.id).collect::<Vec<_>>();
        let nothing = RibbonState::default();
        let chart = RibbonState { objects: 1, has_data: true, decorations: 0b111, ..nothing };
        let two = RibbonState { objects: 2, plain: 2, text: true, ..nothing };
        assert_eq!(ids(Some(chart))[..4], ["ccBtnDecoCagr", "ccBtnOpenDatasheet", "ccBtnAlignLeft", "ccBtnAlignTop"]);
        assert!(ids(Some(two)).contains(&"ccBtnTabSameSize") && ids(Some(two)).contains(&"ccBtnTabSwap"));
        for state in [None, Some(nothing), Some(chart), Some(two)] {
            let found = ids(state);
            assert!((1..=MOST).contains(&found.len()) && found.iter().all(|id| ribbon_enabled(id, state)), "{state:?}: {found:?}");
        }
        with_fake(None, &[], |app| {
            fake_says(&[("Count", 0), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 0), ("ViewType", 9)], &[("FullName", "/Plan.pptx")]);
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            let offered = look()["step"].clone();
            let finds: Value = serde_json::from_str(&answer(&Question::Find(" ".into())).unwrap()).unwrap();
            assert_eq!((&finds["step"], &finds["step"]["id"]), (&offered, &json!("chart")));
            crate::ACTIVE_HOST.take();
        });
    }

    #[test]
    fn what_a_search_runs_is_what_the_ribbon_runs() {
        for tool in TOOLS.iter().filter(|tool| tool.id.starts_with("cc")) {
            NOTES.take();
            assert!(run_ribbon_action(tool.id), "{} does nothing", tool.id);
            assert_eq!(run(tool.id), run(tool.id));
        }
        assert_eq!(run("ccBtnTraining"), ["0 Training is not ready yet."]);
        assert_eq!(run("ccBtnNoSuchThing"), [""; 0]);
        assert_eq!(run("Quit"), [""; 0], "only what stands in the tab");
        let (calls, _) = with_fake(None, &[], |app| {
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            assert_eq!(run("Bold"), [""; 0]);
            fake_refuses("ExecuteMso");
            assert_eq!(run("FontSize"), ["0 Font Size is in the ConsultingCraft tab, under Text."], "a list opens only by hand");
            crate::ACTIVE_HOST.take();
        });
        assert_eq!(times(&calls, "ExecuteMso"), 2);
    }

    #[test]
    fn no_key_stands_for_two_things_or_belongs_to_macos() {
        let keys: Vec<char> = KEYS.iter().flat_map(|(key, ..)| if *key == "1–8" { "12345678" } else { key }.chars()).collect();
        assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len(), "{keys:?}");
        assert!(keys.iter().all(|key| matches!(key, 'A'..='Z' | '1'..='8') && !"FQD".contains(*key)), "{keys:?}");
    }

    #[test]
    fn every_key_runs_its_tool() {
        let keys: Vec<Value> = serde_json::from_str(&answer(&serde_json::from_value(json!("keys")).unwrap()).unwrap()).unwrap();
        assert_eq!(keys[0], json!({ "key": "P", "name": "Smart Painter", "tool": "ccBtnSmartPainter" }));
        // The table of the design, 3.4.
        let letters: String = keys.iter().filter_map(|key| key["key"].as_str()).collect();
        assert_eq!(letters, "PKCWGBSLUHX1–8NYTA");
        for key in &keys {
            let Some(tool) = key["tool"].as_str() else { continue };
            NOTES.take();
            assert!(run_ribbon_action(tool) && !NOTES.take().concat().contains("not ready"), "{key} does nothing");
            let first = &find(key["name"].as_str().unwrap())[0];
            assert!(first.id == tool && first.key == key["key"].as_str(), "{key} is not {first:?}");
        }
    }

    #[test]
    fn a_find_that_lacks_its_chart_waits_for_the_click() {
        const CHART: &[(&str, i32)] = &[("Count", 1), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 0), ("ViewType", 9), ("Left", 9), ("Top", 9), ("Width", 9), ("Height", 9)];
        const NOTHING: &[(&str, i32)] = &[("Count", 0), ("Id", 5), ("SlideID", 7), ("SlideIndex", 1), ("Type", 0), ("ViewType", 9)];
        const TEXTS: &[(&str, &str)] = &[("FullName", "/Plan.pptx"), ("Name", cc_ooxml::TAG_ELEMENT_ID), ("Value", "a")];
        with_fake(None, &[], |app| {
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            for id in ["ccBtnDecoCagr", "ccBtnHighlight"] {
                fake_says(CHART, TEXTS);
                let told = run(id);
                let scene = look();
                assert_eq!((told.len(), scene["waiting"]["what"].as_str()), (1, Some("chart")), "{id}: {told:?}");
                assert_eq!(told[0], format!("0 {}", scene["waiting"]["say"].as_str().unwrap()));
                fake_says(NOTHING, TEXTS);
                assert_eq!(run(id), ["0 There is no chart on this slide. Insert one first."]);
                assert_eq!(look()["waiting"], Value::Null, "there is nothing to click");
            }
            crate::ACTIVE_HOST.take();
        });
    }
}
