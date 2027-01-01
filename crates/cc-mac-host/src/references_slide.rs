//! The References slide at the end of the deck: made on a click, and then kept up with what is cited.

use cc_office_com::HostError;

use crate::com::{ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;

/// On a slide: it is one of ours.
pub(crate) const TAG_REFSLIDE: &str = "CC_REFSLIDE";
/// On its list: what we wrote there, so that words typed over it are left alone.
pub(crate) const TAG_REFPAGE: &str = "CC_REFPAGE";
// lean: a fixed number to a slide; very long entries can run over its edge.
const PER_SLIDE: usize = 14;

/// What became of the References slides.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Pages {
    pub(crate) is_written: bool,
    /// One that should say something else was changed by hand, and stays.
    pub(crate) is_typed_over: bool,
}

impl MacPowerPointHost {
    /// Writes the list on the References slides, adding slides where there are too few. Without `make`, only where
    /// there is one already.
    pub(crate) fn write_reference_slides(&self, lines: &[String], make: bool) -> Result<Pages, HostError> {
        let mut done = Pages::default();
        let there: Vec<ComDispatch> = self.slides()?.into_iter().map(|(_, slide)| slide).filter(|slide| self.tag_on(slide, TAG_REFSLIDE).is_some()).collect();
        if there.is_empty() && !make {
            return Ok(done);
        }
        let pages: Vec<String> = lines.chunks(PER_SLIDE).map(|page| page.join("\r")).collect();
        // lean: a page left over is emptied, not deleted: something else may have been put on it.
        for i in 0..pages.len().max(there.len()) {
            let page = pages.get(i).map_or("", String::as_str);
            match there.get(i) {
                Some(slide) => self.rewrite_reference_page(slide, page, &mut done)?,
                None => {
                    self.add_reference_slide(page)?;
                    done.is_written = true;
                }
            }
        }
        Ok(done)
    }

    fn rewrite_reference_page(&self, slide: &ComDispatch, page: &str, done: &mut Pages) -> Result<(), HostError> {
        let mut is_there = page.is_empty();
        for shape in self.items(&slide.get_dispatch("Shapes")?)? {
            let Some(old) = self.tag_on(&shape, TAG_REFPAGE) else { continue };
            let range = shape.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
            // Written again only when it says something else: that would flatten what was formatted in it.
            let now = range.get_string("Text")?;
            is_there |= now == page;
            if now != page && old.strip_prefix('=') == Some(now.as_str()) {
                (is_there, done.is_written) = (true, true);
                range.put_prop("Text", ComVariant::from_str(page, self.app.ops()))?;
                self.set_tag(&shape, TAG_REFPAGE, &format!("={page}"))?;
            }
        }
        done.is_typed_over |= !is_there;
        Ok(())
    }

    fn add_reference_slide(&self, page: &str) -> Result<(), HostError> {
        let ops = self.app.ops();
        let number = |v: f64| ComVariant::from_f32(v as f32, ops);
        let presentation = self.active_presentation()?;
        let layouts = self.items(&presentation.get_dispatch("SlideMaster")?.get_dispatch("CustomLayouts")?)?;
        // lean: found by its English name, else the second layout, which is that one in PowerPoint's own themes.
        let named = layouts.iter().find(|layout| layout.get_string("Name").is_ok_and(|name| name == "Title and Content"));
        let layout = named.or_else(|| layouts.get(1)).or_else(|| layouts.first()).ok_or(HostError::NoActivePresentation)?;
        let slides = presentation.get_dispatch("Slides")?;
        let at = ComVariant::from_i32(slides.get_i32("Count")? + 1, ops);
        let slide = dispatch(slides.call_method("AddSlide", &[at, ComVariant::from_dispatch(layout)])?, "Slides.AddSlide")?;
        self.set_tag(&slide, TAG_REFSLIDE, "1")?;
        let shapes = slide.get_dispatch("Shapes")?;
        if let Ok(title) = shapes.get_dispatch("Title") {
            title.get_dispatch("TextFrame")?.get_dispatch("TextRange")?.put_prop("Text", ComVariant::from_str("References", ops))?;
        }
        let places = shapes.get_dispatch("Placeholders")?;
        let body = if places.get_i32("Count")? >= 2 {
            dispatch(places.call_get_with_args("Item", &[ComVariant::from_i32(2, ops)])?, "Placeholders.Item")?
        } else {
            let size = presentation.get_dispatch("PageSetup")?;
            let (width, height) = (size.get_f64("SlideWidth")?, size.get_f64("SlideHeight")?);
            let args = [ComVariant::from_i32(1, ops), number(48.0), number(108.0), number(width - 96.0), number(height - 144.0)];
            dispatch(shapes.call_method("AddTextbox", &args)?, "Shapes.AddTextbox")?
        };
        let range = body.get_dispatch("TextFrame")?.get_dispatch("TextRange")?;
        range.put_prop("Text", ComVariant::from_str(page, ops))?;
        // The entries are numbered already, and fourteen of them have to fit.
        range.get_dispatch("ParagraphFormat")?.get_dispatch("Bullet")?.put_prop("Visible", ComVariant::from_i32(0, ops))?;
        range.get_dispatch("Font")?.put_prop("Size", number(12.0))?;
        self.set_tag(&body, TAG_REFPAGE, &format!("={page}"))
    }
}

#[cfg(test)]
mod tests {
    use crate::art::tests::{fake_host, fake_says, times, with_fake};

    /// How often a slide is added for so many lines, when there is none yet.
    fn added(lines: usize, make: bool) -> usize {
        let (calls, done) = with_fake(None, &[], |app| {
            fake_says(&[("Count", 2), ("SlideID", 7), ("Id", 5), ("SlideWidth", 960), ("SlideHeight", 540)], &[("Name", "Title and Content")]);
            let lines: Vec<String> = (1..=lines).map(|n| format!("{n}. Study")).collect();
            fake_host(app).write_reference_slides(&lines, make)
        });
        done.unwrap();
        times(&calls, "AddSlide")
    }

    #[test]
    fn a_list_is_written_only_when_it_changed_and_never_over_what_was_typed() {
        let written = |texts: &'static [(&'static str, &'static str)], line: &str| {
            let (calls, done) = with_fake(None, &[], |app| {
                fake_says(&[("Count", 1), ("SlideID", 7)], texts);
                fake_host(app).write_reference_slides(&[line.to_string()], false)
            });
            done.unwrap();
            times(&calls, "Text=")
        };
        const OURS: &[(&str, &str)] = &[("CC_REFSLIDE", "1"), ("CC_REFPAGE", "=1. Study"), ("Text", "1. Study")];
        const TYPED: &[(&str, &str)] = &[("CC_REFSLIDE", "1"), ("CC_REFPAGE", "=1. Study"), ("Text", "1. My own words")];
        assert_eq!([written(OURS, "1. Study"), written(OURS, "1. Other"), written(TYPED, "1. Other")], [0, 1, 0]);
    }

    #[test]
    fn a_slide_is_made_only_when_asked_and_one_for_every_fourteen() {
        assert_eq!([added(3, false), added(3, true), added(15, true), added(0, true)], [0, 1, 2, 0]);
    }
}
