//! Smart Table: a grid of boxes without gaps, whose rows can be sorted and shaded.

use crate::com::{ole_color_to_rgb, rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::{boxes_of, symbols_of};
use crate::host::MacPowerPointHost;
use crate::smart::cell;
use crate::take_over::forget_looks;
use crate::hint;
use cc_charts::style::{mix, Look};
use cc_core::decimals::swap_dot_comma;
use cc_core::indicators::{CheckboxState, IndicatorState};
use cc_core::smartgrid::{sort_rows, GridKind, Live, SortKey};
use cc_datasheet::clipboard::parse_numeric_token;
use cc_office_com::{HostError, OfficeHost, ShapeSnapshot, TableEdit};
use std::collections::BTreeMap;

/// The fills of the shaded and of the other rows, and what the others have on a slide of another color. Without a theme,
/// those of tables from before there were any.
pub(crate) fn bands(look: Option<Look>, slide_rgb: Option<u32>) -> [u32; 3] {
    let Some(s) = look.map(Look::style) else { return [0xE2E8F0, 0xFFFFFF, 0xFFFFFF] };
    let (plain, other) = if slide_rgb == Some(s.card) { (s.ground, s.card) } else { (s.card, s.ground) };
    [mix(s.card, s.ink, 8), plain, other]
}

/// The text of a cell counts before its symbol. Balls go by how full they are, checkboxes from cross to tick.
fn sort_key(text: &str, symbol: Option<&IndicatorState>, decimal_comma: bool) -> SortKey {
    let text = text.trim().to_lowercase();
    if let Some(number) = parse_numeric_token(&if decimal_comma { swap_dot_comma(&text) } else { text.clone() }) {
        let unit = text.trim_end_matches(')').rsplit(|c: char| !c.is_alphabetic()).next();
        let times = match unit.unwrap_or("") {
            "k" => 1e3,
            "m" | "mm" => 1e6,
            "b" | "bn" => 1e9,
            "t" => 1e12,
            _ => 1.0,
        };
        return SortKey::Number(number * times);
    }
    match symbol {
        _ if !text.is_empty() => SortKey::Text(text),
        Some(IndicatorState::HarveyBall { filled, segments }) => SortKey::Number(f64::from(*filled) / f64::from(*segments)),
        Some(IndicatorState::Checkbox { state }) => SortKey::Number(match state {
            CheckboxState::Cross => -1.0,
            CheckboxState::Empty => 0.0,
            CheckboxState::Checked => 1.0,
        }),
        None => SortKey::Empty,
    }
}

/// The first table cell among these shapes, also one whose symbol is selected.
pub(crate) fn table_cell(shapes: &[ShapeSnapshot], ids: &[u32]) -> Option<u32> {
    let is_table = |id: &u32| shapes.iter().any(|s| s.shape_id == *id && cell(s).is_some_and(|c| c.kind == GridKind::Table));
    boxes_of(shapes, ids).into_iter().find(is_table)
}

impl MacPowerPointHost {
    pub(crate) fn edit_table(&self, ids: &[u32], edit: TableEdit) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let Some(chosen) = table_cell(&snap.shapes, ids) else { return Err(hint("Click a cell of a Smart Table first.")) };
        let mut board = self.board(&snap)?;
        self.edit_step(|| {
            self.adopt_all(&mut board);
            let (mut own, rest) = board.take_grid_of(chosen);
            if edit == TableEdit::Shade {
                self.shade_rows(&board.shapes, &own, true)?;
            } else if let Some(column) = own.iter().find(|c| c.id == chosen).map(|c| c.cell.place[0]) {
                let decimal_comma = self.has_decimal_comma();
                let text = |id| snap.shapes.iter().find(|s| s.shape_id == id).and_then(|s| s.text.as_deref()).unwrap_or("");
                sort_rows(&mut own, column, edit == TableEdit::SortDown, |id| sort_key(text(id), symbols_of(&snap.shapes, &[id]).first().map(|s| &s.1), decimal_comma));
            }
            board.boxes = [rest, own].concat();
            self.settle(&mut board, true).map(|_| ())
        })?;
        forget_looks();
        Ok(())
    }

    /// Brings the shading back in step with the rows of a table, if it has any. With `toggle`, switches it on or off.
    // lean: the fills say whether a table is shaded, so it stays plain once the user deletes all its shaded rows.
    pub(crate) fn shade_rows(&self, shapes: &BTreeMap<u32, ComDispatch>, cells: &[Live], toggle: bool) -> Result<(), HostError> {
        let mut fills = Vec::new();
        let bands = bands(cells.first().and_then(|c| c.cell.look.as_deref()).map(Look::from_id), self.slide_rgb(&self.active_slide()?));
        for c in cells.iter().filter(|c| c.cell.kind == GridKind::Table) {
            let fill = shapes[&c.id].get_dispatch("Fill")?;
            let color = fill.get_dispatch("ForeColor")?;
            let rgb = (fill.get_i32("Visible")? != 0).then_some(ole_color_to_rgb(color.get_u32("RGB")?));
            fills.push((c.cell.place[1], color, rgb));
        }
        let is_shaded = fills.iter().any(|f| f.2 == Some(bands[0]));
        for (row, color, rgb) in fills.into_iter().filter(|_| is_shaded || toggle) {
            let new = if is_shaded && toggle { rgb.filter(|rgb| *rgb == bands[0]).map(|_| bands[1]) } else { band(row, rgb, bands) };
            if let Some(new) = new {
                color.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(new), self.app.ops()))?;
            }
        }
        Ok(())
    }
}

/// The fill a cell of a shaded table should get, if it has another. Colors the user chose stay.
fn band(row: usize, fill: Option<u32>, bands: [u32; 3]) -> Option<u32> {
    let want = bands[usize::from(row % 2 == 0)];
    fill.filter(|fill| row > 0 && *fill != want && bands.contains(fill)).map(|_| want)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a deck with decimal comma the point and the comma swap places before the cell is read.
    #[test]
    fn a_decimal_below_one_is_sorted_as_one_in_either_kind_of_deck() {
        for (text, decimal_comma) in [("0,625", false), ("0.625", true), ("0,625", true)] {
            assert_eq!(sort_key(text, None, decimal_comma), SortKey::Number(0.625), "{text} {decimal_comma}");
        }
    }

    #[test]
    fn a_cell_is_sorted_by_its_number_its_words_or_its_symbol() {
        let text = |t: &str| sort_key(t, None, false);
        assert_eq!(text("€1,200"), SortKey::Number(1200.0));
        assert!(text("(3.5%)") < text("0%") && text("0%") < text("12 %"));
        assert!(text("$900k") < text("$1.2M") && text("$1.2m") < text("1bn"), "the unit counts");
        assert!(text("Alpha") < text("beta") && text("9") < text("Alpha"), "capitals do not matter");
        assert_eq!(text(" \r"), SortKey::Empty);
        assert_ne!(text("n/a"), SortKey::Empty, "a word like any other");

        let symbol = |s: IndicatorState| sort_key("", Some(&s), false);
        assert!(symbol(IndicatorState::harvey(1, 4)) < symbol(IndicatorState::harvey(1, 2)));
        let tick = |state| symbol(IndicatorState::Checkbox { state });
        assert!(tick(CheckboxState::Cross) < tick(CheckboxState::Empty) && tick(CheckboxState::Empty) < tick(CheckboxState::Checked));
        assert_eq!(sort_key("7", Some(&IndicatorState::harvey(1, 4)), false), SortKey::Number(7.0), "the text counts first");
    }

    #[test]
    fn a_deck_with_decimal_commas_is_sorted_by_them() {
        let text = |t: &str| sort_key(t, None, true);
        assert_eq!((text("€1.200"), text("1,5"), text("1.234,5")), (SortKey::Number(1200.0), SortKey::Number(1.5), SortKey::Number(1234.5)));
        assert_eq!(text("Dr. No, Mr. X"), SortKey::Text("dr. no, mr. x".into()));
    }

    #[test]
    fn shading_follows_the_rows_but_never_a_color_of_the_user() {
        for (look, slide) in [(None, None), (Some(Look::HOUSE), None), (Some(Look::HOUSE), Some(0xFFFFFF)), (Some(Look::SLATE), Some(0xFFFFFF))] {
            let bands = bands(look, slide);
            let [shade, plain, other] = bands;
            assert_ne!(Some(plain), slide, "a row can be seen");
            let band = |row, fill| band(row, fill, bands);
            assert_eq!(band(1, Some(other)), Some(shade), "a table from a slide of another color");
            assert_eq!([1, 2, 3].map(|row| band(row, Some(plain))), [Some(shade), None, Some(shade)]);
            assert_eq!([1, 2, 3].map(|row| band(row, Some(shade))), [None, Some(plain), None], "after its row was moved");
            assert_eq!(band(1, Some(0xD97706)), None);
            assert_eq!((band(0, Some(plain)), band(1, None)), (None, None), "neither the header nor a cell without a fill");
        }
    }
}
