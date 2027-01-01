//! The lines of the agenda list for the overlay, which draws a grip beside each: dragging one moves the section.

use crate::arrange::tag;
use crate::com::ComVariant;
use crate::deck::{read_tag, Field, TAG_FIELD};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use cc_office_com::{HostError, RectPt, SelectionSnapshot, ShapeSnapshot};
use serde::Serialize;
use std::cell::RefCell;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AgendaList {
    shape_id: u32,
    lines: Vec<AgendaLine>,
}

#[derive(Debug, Clone, Serialize)]
struct AgendaLine {
    level: u8,
    /// Without the space behind the line.
    bounds_pt: RectPt,
    /// How high its first row is; a long name has more than one.
    row_pt: f64,
}

thread_local! {
    /// The last list, with the slide and the text box it was read from.
    static LAST: RefCell<Option<((u32, ShapeSnapshot), AgendaList)>> = const { RefCell::new(None) };
}

/// The level of each line. `None` for any other text box, for topics that are no sections, and while somebody adds or
/// deletes a line.
fn levels_of(shape: &ShapeSnapshot) -> Option<Vec<u8>> {
    let (Field::Contents, look) = read_tag(tag(shape, TAG_FIELD)?)? else { return None };
    let level = |sign: u8| sign.is_ascii_digit().then(|| sign - b'0');
    let levels: Vec<u8> = look.split(' ').next()?.bytes().map(level).collect::<Option<_>>()?;
    (levels.len() > 1 && levels.len() == shape.text.as_ref()?.split('\r').count()).then_some(levels)
}

impl MacPowerPointHost {
    /// The scene asks for this many times a second, so PowerPoint is only asked when the text box has changed.
    pub(crate) fn agenda_list(&self, snap: &SelectionSnapshot) -> Option<AgendaList> {
        let (shape, levels) = snap.shapes.iter().find_map(|shape| Some((shape, levels_of(shape)?)))?;
        let now = (snap.active_slide_id, shape.clone());
        if let Some(list) = LAST.with_borrow(|last| last.as_ref().filter(|(was, _)| *was == now).map(|(_, list)| list.clone())) {
            return Some(list);
        }
        let list = self.read_agenda_list(shape, &levels).ok()?;
        LAST.set(Some((now, list.clone())));
        Some(list)
    }

    fn read_agenda_list(&self, shape: &ShapeSnapshot, levels: &[u8]) -> Result<AgendaList, HostError> {
        let text = self.find_shape_by_id(&self.active_slide()?, shape.shape_id)?.get_dispatch("TextFrame2")?.get_dispatch("TextRange")?;
        let line = |(i, level): (usize, &u8)| {
            let args = [i as i32 + 1, 1].map(|v| ComVariant::from_i32(v, self.app.ops()));
            let paragraph = dispatch(text.call_get_with_args("Paragraphs", &args)?, "Paragraphs")?;
            let rows = paragraph.call_get_with_args("Lines", &[]).and_then(|rows| dispatch(rows, "Lines")?.get_i32("Count")).unwrap_or(1);
            // PowerPoint counts the space behind a line as part of it.
            let height = paragraph.get_f64("BoundHeight")? - paragraph.get_dispatch("ParagraphFormat")?.get_f64("SpaceAfter")?;
            let bounds_pt = RectPt { top: paragraph.get_f64("BoundTop")?, height: height.max(0.0), ..shape.bounds_pt };
            Ok(AgendaLine { level: *level, bounds_pt, row_pt: bounds_pt.height / f64::from(rows.max(1)) })
        };
        Ok(AgendaList { shape_id: shape.shape_id, lines: levels.iter().enumerate().map(line).collect::<Result<_, HostError>>()? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_office_com::ShapeOp;

    fn levels(tag: &str, text: &str) -> Option<Vec<u8>> {
        levels_of(&ShapeSnapshot {
            shape_id: 7,
            name: String::new(),
            bounds_pt: RectPt { left: 336.0, top: 56.0, width: 580.0, height: 430.0 },
            z_order: 1,
            fill_rgb: None,
            line_rgb: None,
            line_weight_pt: None,
            line_dash_style: None,
            font_name: None,
            font_size_pt: None,
            has_text: true,
            text: Some(text.into()),
            tags: vec![(TAG_FIELD.into(), tag.into())],
        })
    }

    #[test]
    fn only_a_list_of_sections_can_be_put_in_order() {
        assert_eq!(levels("agenda_slide 0110 24 slate 9c3f", "Market\t3\rEurope\t5\rAsia\t7\rPlan\t9"), Some(vec![0, 1, 1, 0]));
        assert_eq!(levels("agenda_slide - 24 slate", "First topic\rSecond topic"), None, "typed topics are no sections");
        assert_eq!(levels("agenda_slide 0 24 slate", "Market\t3"), None, "there is no other place for it");
        assert_eq!(levels("agenda 01*", "Market\rEurope"), None, "the list on a section slide");
        assert_eq!(levels("agenda_slide 00 24 slate", "Market\t3\rPlan\t9\rNew"), None, "a line that is no section yet");
        assert_eq!(levels("agenda_slide", "Market\t3\rPlan\t9"), None);
    }

    #[test]
    fn the_message_of_a_dropped_line_is_understood() {
        let op: ShapeOp = serde_json::from_str(r#"{"op":"move_agenda_line","shape_id":7,"from":1,"to":4}"#).unwrap();
        assert_eq!(op, ShapeOp::MoveAgendaLine { shape_id: 7, from: 1, to: 4 });
        assert!(serde_json::from_str::<ShapeOp>(r#"{"op":"move_agenda_line","shape_id":7,"from":-1,"to":4}"#).is_err());
    }
}
