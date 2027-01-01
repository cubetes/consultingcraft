//! Copy Data for think-cell: the numbers of the selected chart on the clipboard, for a colleague who has it.

use crate::chart_host::DATA_GONE;
use crate::host::MacPowerPointHost;
use crate::overlay_bridge::{self, Sign};
use crate::{arrange, hint, waiting, window};
use cc_charts::sequence::SequenceChartModel;
use cc_charts::thinkcell;
use cc_datasheet::Datasheet;
use cc_office_com::{HostError, Needed, OfficeHost};
use cc_ooxml::TAG_ELEMENT_ID;
use std::ffi::CStr;

/// Puts the numbers of this chart on a pasteboard, without a name on the clipboard, and says what was done.
fn copy(model: &SequenceChartModel, ds: &Datasheet, board: Option<&CStr>) -> Result<String, HostError> {
    let table = thinkcell::table(model, ds).map_err(hint)?;
    if !window::copy_text(board, &thinkcell::text(&table, window::writes_decimal_comma())) {
        return Err(hint("The numbers could not be copied. Try again."));
    }
    let title = model.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let of = if title.is_empty() { title } else { format!(" of “{title}”") };
    let said = format!("The numbers{of} are copied, ready to paste into the data sheet of {} in think-cell.\n{}", thinkcell::kind_name(model.kind), thinkcell::left_behind(model, ds));
    Ok(said.trim_end().into())
}

impl MacPowerPointHost {
    pub(crate) fn copy_for_thinkcell(&self) -> Result<(), HostError> {
        let snap = self.selection_snapshot()?;
        let selected = snap.shapes.iter().filter(|s| snap.selected_shape_ids.contains(&s.shape_id));
        let [chart] = waiting::those_that_do(Needed::Chart, selected)[..] else {
            return Err(match snap.shapes.iter().any(|s| arrange::tag(s, TAG_ELEMENT_ID).is_some()) {
                true => HostError::Missing { what: Needed::Chart, say: "Click the chart you want to copy.".into() },
                false => hint("There is no chart on this slide. Insert one first."),
            });
        };
        let slide_id = snap.active_slide_id;
        let pkg = self.read_slide_package(slide_id)?.ok_or_else(|| HostError::Unsupported(DATA_GONE.into()))?;
        let (model, ds) = self.open_chart(slide_id, &pkg, arrange::tag(chart, TAG_ELEMENT_ID).unwrap_or_default())?;
        overlay_bridge::show_note(&copy(&model, &ds, None)?, Sign::Done, None);
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::art::tests::{fake_host, with_fake};
    use crate::overlay_bridge::tests::NOTES;
    use crate::window;
    use cc_charts::sequence::SequenceChartKind;
    use cc_ooxml::persistence::RectPtBaseline;
    use std::ffi::CString;

    #[test]
    fn the_numbers_are_on_the_pasteboard_and_what_stays_behind_is_named() {
        // Never the clipboard: that is the user's.
        let board = CString::new(format!("com.consultingcraft.test.{}", std::process::id())).unwrap();
        let bounds = RectPtBaseline { left: 0.0, top: 0.0, width: 600.0, height: 400.0 };
        let mut model = SequenceChartModel::new("c1", SequenceChartKind::StackedColumn, bounds);
        model.part_colors.insert(0, 0xFF0000);
        model.title = "Revenue,\r€m".into();
        let rows = [["", "2024"], ["Products", "1"]].map(|row| row.map(str::to_string).to_vec());
        let said = copy(&model, &Datasheet::from_rows("t", &rows), Some(&board)).unwrap();
        assert_eq!(window::take_text(&board).as_deref(), Some("\t2024\nProducts\t1"));
        assert_eq!(said, "The numbers of “Revenue, €m” are copied, ready to paste into the data sheet of a stacked column chart in think-cell.\nYour colors do not travel.");
        // No title and nothing that stays behind: one line.
        model.title.clear();
        model.part_colors.clear();
        let said = copy(&model, &Datasheet::from_rows("t", &rows), Some(&board)).unwrap();
        assert_eq!(said, "The numbers are copied, ready to paste into the data sheet of a stacked column chart in think-cell.");
        window::take_text(&board);
    }

    #[test]
    fn the_action_asks_for_a_chart() {
        NOTES.take();
        with_fake(None, &[], |app| {
            crate::ACTIVE_HOST.set(Some(fake_host(app)));
            assert!(crate::run_ribbon_action("ccBtnCopyForThinkCell"));
            crate::ACTIVE_HOST.set(None);
        });
        assert_eq!(NOTES.take(), ["0 There is no chart on this slide. Insert one first."]);
    }
}
