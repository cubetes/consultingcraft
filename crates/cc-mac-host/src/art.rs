//! Draws the picture of a theme into a slide layout.

use crate::com::{rgb_to_ole_color, ComDispatch, ComVariant};
use crate::elements::dispatch;
use crate::host::MacPowerPointHost;
use crate::write_log_line;
use cc_charts::pattern::{color_at, drawing, Page, Paint, Piece, Shape, Stop};
use cc_charts::style::Style;
use cc_office_com::{HostError, OfficeHost};

const NAME: &str = "Section Pattern";
const MSO_SHAPE_RECTANGLE: i32 = 1;
const MSO_SHAPE_OVAL: i32 = 9;
const MSO_SHAPE_ROUND_TOP: i32 = 152;
const MSO_SEGMENT_LINE: i32 = 0;
const MSO_SEGMENT_CURVE: i32 = 1;
const MSO_EDITING_AUTO: i32 = 0;
const MSO_EDITING_CORNER: i32 = 1;
const MSO_GRADIENT_HORIZONTAL: i32 = 1;
const MSO_SEND_TO_BACK: i32 = 1;

impl MacPowerPointHost {
    /// The drawing of the theme as one group behind everything.
    pub(crate) fn add_art(&self, slide: &ComDispatch, style: &Style, page: Page) -> Result<ComDispatch, HostError> {
        let (width, height) = self.active_slide_transform()?.slide_size_pt;
        let k = height / 540.0;
        let (group, refused) = draw(&slide.get_dispatch("Shapes")?, &drawing(style, page, width / k), k)?;
        if let Some(err) = refused {
            write_log_line(&format!("event=art_made_plainer page={page:?} err=\"{err}\""));
        }
        Ok(group)
    }
}

/// Makes the pieces and groups them. What PowerPoint refuses is made plainer or left out, and the first refusal comes back
/// for the log. It is an error only if there is nothing at all.
fn draw(shapes: &ComDispatch, pieces: &[Piece], k: f64) -> Result<(ComDispatch, Option<HostError>), HostError> {
    let ops = shapes.ops();
    let mut refused = None;
    let (mut made, mut names) = (Vec::new(), Vec::new());
    for (i, piece) in pieces.iter().enumerate() {
        let Some(shape) = kept(add_shape(shapes, piece, k), &mut refused) else { continue };
        let name = format!("{NAME} {}", i + 1);
        let done = shape.put_prop("Name", ComVariant::from_str(&name, ops)).and_then(|_| paint(&shape, &piece.paint, k, &mut refused));
        if kept(done, &mut refused).is_some() {
            made.push(shape);
            names.push(name);
        } else {
            let _ = shape.call_method("Delete", &[]);
        }
    }
    let Some(first) = made.first() else {
        return Err(refused.unwrap_or_else(|| HostError::Internal("a drawing without pieces".into())));
    };
    // A drawing is all lines or all areas, so what new shapes have too much goes for all of them at once.
    let extra = if matches!(pieces[0].paint, Paint::Line { .. }) { "Fill" } else { "Line" };
    let clean = |shape: &ComDispatch| [extra, "Shadow"].into_iter().try_for_each(|part| shape.get_dispatch(part)?.put_prop("Visible", ComVariant::from_i32(0, ops)));
    let range = ComVariant::from_str_array(&names, ops)
        .ok_or_else(|| HostError::Internal("no list of names".into()))
        .and_then(|names| dispatch(shapes.call_get_with_args("Range", &[names])?, "Shapes.Range"));
    let range = kept(range, &mut refused);
    if range.as_ref().and_then(|range| kept(clean(range), &mut refused)).is_none() {
        made.iter().for_each(|shape| drop(clean(shape)));
    }
    let group = range.map(|range| dispatch(range.call_method("Group", &[])?, "ShapeRange.Group"));
    let Some(group) = group.and_then(|group| kept(group, &mut refused)) else { return Ok((first.clone(), refused)) };
    for (part, text) in [("Name", NAME), ("AlternativeText", "")] {
        kept(group.put_prop(part, ComVariant::from_str(text, ops)), &mut refused);
    }
    kept(group.call_method("ZOrder", &[ComVariant::from_i32(MSO_SEND_TO_BACK, ops)]), &mut refused);
    Ok((group, refused))
}

/// Remembers the first refusal.
pub(crate) fn kept<T>(result: Result<T, HostError>, refused: &mut Option<HostError>) -> Option<T> {
    let err = match result {
        Ok(value) => return Some(value),
        Err(err) => err,
    };
    refused.get_or_insert(err);
    None
}

fn add_shape(shapes: &ComDispatch, piece: &Piece, k: f64) -> Result<ComDispatch, HostError> {
    let ops = shapes.ops();
    let int = |v: i32| ComVariant::from_i32(v, ops);
    let pt = |v: f64| ComVariant::from_f32((v * k) as f32, ops);
    let kind = match &piece.shape {
        Shape::Rectangle => MSO_SHAPE_RECTANGLE,
        Shape::Oval => MSO_SHAPE_OVAL,
        Shape::RoundTop => MSO_SHAPE_ROUND_TOP,
        Shape::Path { steps, is_closed } => return free_shape(shapes, steps, *is_closed, k),
    };
    let args: Vec<ComVariant> = std::iter::once(int(kind)).chain(piece.at.map(pt)).collect();
    let shape = dispatch(shapes.call_method("AddShape", &args)?, "Shapes.AddShape")?;
    if kind == MSO_SHAPE_ROUND_TOP {
        shape.get_dispatch("Adjustments")?.put_item(1, ComVariant::from_f32(0.5, ops))?;
    }
    Ok(shape)
}

/// Every step is a line to its last point, or a curve with two handles before that. `k` is the scale.
pub(crate) fn free_shape(shapes: &ComDispatch, steps: &[[(f64, f64); 3]], is_closed: bool, k: f64) -> Result<ComDispatch, HostError> {
    let Some(&start) = steps.first() else {
        return Err(HostError::InvalidArgument("Empty shape steps.".into()));
    };
    let ops = shapes.ops();
    let int = |v: i32| ComVariant::from_i32(v, ops);
    let pt = |v: f64| ComVariant::from_f32((v * k) as f32, ops);
    let builder = dispatch(shapes.call_method("BuildFreeform", &[int(MSO_EDITING_CORNER), pt(start[2].0), pt(start[2].1)])?, "Shapes.BuildFreeform")?;
    let closing = (is_closed && steps[steps.len() - 1][2] != start[2]).then_some(&start);
    for [a, b, end] in steps[1..].iter().chain(closing) {
        let (kind, editing, points) = if a == end { (MSO_SEGMENT_LINE, MSO_EDITING_AUTO, &[end][..]) } else { (MSO_SEGMENT_CURVE, MSO_EDITING_CORNER, &[a, b, end][..]) };
        let args: Vec<ComVariant> = [int(kind), int(editing)].into_iter().chain(points.iter().flat_map(|p| [pt(p.0), pt(p.1)])).collect();
        builder.call_method("AddNodes", &args)?;
    }
    dispatch(builder.call_method("ConvertToShape", &[])?, "FreeformBuilder.ConvertToShape")
}

/// Colors the shape. A gradient that PowerPoint refuses becomes its middle color.
fn paint(shape: &ComDispatch, paint: &Paint, k: f64, refused: &mut Option<HostError>) -> Result<(), HostError> {
    let ops = shape.ops();
    let part = shape.get_dispatch(if matches!(paint, Paint::Line { .. }) { "Line" } else { "Fill" })?;
    part.put_prop("Visible", ComVariant::from_i32(-1, ops))?;
    match paint {
        Paint::Plain(rgb) => set_color(&part, "ForeColor", *rgb),
        Paint::Line { rgb, weight_pt } => {
            part.put_prop("Weight", ComVariant::from_f32((weight_pt * k) as f32, ops))?;
            set_color(&part, "ForeColor", *rgb)
        }
        Paint::Gradient { angle, stops } => {
            if kept(shade(&part, *angle, stops), refused).is_some() {
                return Ok(());
            }
            let middle = color_at(stops, 0.5);
            part.call_method("Solid", &[])?;
            set_color(&part, "ForeColor", middle.rgb)?;
            part.put_prop("Transparency", ComVariant::from_f32(middle.transparency as f32, ops))
        }
    }
}

pub(crate) fn shade(fill: &ComDispatch, angle: f64, stops: &[Stop]) -> Result<(), HostError> {
    let (Some(&first), Some(&last)) = (stops.first(), stops.last()) else {
        return Ok(());
    };
    let ops = fill.ops();
    let number = |v: f64| ComVariant::from_f32(v as f32, ops);
    fill.call_method("TwoColorGradient", &[ComVariant::from_i32(MSO_GRADIENT_HORIZONTAL, ops), ComVariant::from_i32(1, ops)])?;
    // A new gradient runs down.
    if (angle - 90.0).abs() > 0.01 {
        fill.put_prop("GradientAngle", number(angle))?;
    }
    let there = fill.get_dispatch("GradientStops")?;
    // Both ends before the others, which change the numbers.
    for (i, end) in [(1, first), (2, last)] {
        let stop = dispatch(there.call_get_with_args("Item", &[ComVariant::from_i32(i, ops)])?, "GradientStops.Item")?;
        // Not as BackColor before: a plain fill does not keep it, and the gradient ends in white.
        set_color(&stop, "Color", end.rgb)?;
        if end.transparency > 0.0 {
            stop.put_prop("Transparency", number(end.transparency))?;
        }
    }
    if stops.len() > 2 {
        for stop in &stops[1..stops.len() - 1] {
            there.call_method("Insert", &[ComVariant::from_u32(rgb_to_ole_color(stop.rgb), ops), number(stop.at), number(stop.transparency)])?;
        }
    }
    Ok(())
}

pub(crate) fn set_color(part: &ComDispatch, which: &str, rgb: u32) -> Result<(), HostError> {
    part.get_dispatch(which)?.put_prop("RGB", ComVariant::from_u32(rgb_to_ole_color(rgb), part.ops()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::com::tests::{mock_alloc_bstr, mock_bstr_len, mock_free_bstr, mock_variant_clear};
    use crate::com::{DispParams, ExcepInfo, IDispatchVtbl, RawVariant, VariantOps, DISPATCH_PROPERTYPUT, VT_BSTR, VT_DISPATCH, VT_I4, VT_R4};
    use crate::frameworks::PowerPointFrameworks;
    use crate::host::MacPowerPointHost;
    use cc_charts::style::Look;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;

    const PAGES: [Page; 3] = [Page::Title, Page::Chapter, Page::SubChapter];

    /// A PowerPoint in which every object is the same one. It writes down what is called, and refuses what it is told to.
    #[derive(Default)]
    struct Fake {
        names: RefCell<Vec<String>>,
        calls: RefCell<Vec<(String, Vec<f64>)>>,
        refuses: Cell<Option<(&'static str, usize)>>,
        /// What it says when asked for one of these. To every other question it answers with itself.
        /// It remembers a number that is put in one of them.
        numbers: RefCell<Vec<(&'static str, i32)>>,
        texts: Cell<&'static [(&'static str, &'static str)]>,
    }

    thread_local!(static FAKE: Fake = Fake::default());

    unsafe extern "C" fn query(this: *mut c_void, _: *const [u8; 16], to: *mut *mut c_void) -> i32 {
        *to = this;
        0
    }
    unsafe extern "C" fn count(_: *mut c_void) -> u32 {
        1
    }
    unsafe extern "C" fn no_info_count(_: *mut c_void, _: *mut u32) -> i32 {
        -1
    }
    unsafe extern "C" fn no_info(_: *mut c_void, _: u32, _: u32, _: *mut *mut c_void) -> i32 {
        -1
    }
    unsafe extern "C" fn id_of(_: *mut c_void, _: *const [u8; 16], names: *const *const u16, _: u32, _: u32, id: *mut i32) -> i32 {
        let units: Vec<u16> = (0..).map(|i| *(*names).add(i)).take_while(|unit| *unit != 0).collect();
        FAKE.with(|fake| {
            let mut known = fake.names.borrow_mut();
            known.push(String::from_utf16(&units).unwrap());
            *id = known.len() as i32 - 1;
        });
        0
    }
    #[allow(clippy::too_many_arguments)]
    unsafe extern "C" fn invoke(this: *mut c_void, id: i32, _: *const [u8; 16], _: u32, flags: u16, params: *mut DispParams, to: *mut RawVariant, _: *mut ExcepInfo, _: *mut u32) -> i32 {
        let args = (0..(*params).c_args as usize).rev().map(|i| {
            let arg = *(*params).rgvarg.add(i);
            match arg.vt {
                VT_R4 => f64::from(f32::from_bits(arg.data[0] as u32)),
                VT_BSTR => 0.0,
                _ => f64::from(arg.data[0] as u32 as i32),
            }
        });
        let (args, is_put) = (args.collect::<Vec<f64>>(), flags == DISPATCH_PROPERTYPUT);
        let key = (0..(*params).c_args as usize).map(|i| *(*params).rgvarg.add(i)).find(|arg| arg.vt == VT_BSTR).map(|arg| {
            let units = arg.data[0] as *mut u16;
            String::from_utf16_lossy(std::slice::from_raw_parts(units, mock_bstr_len(units) as usize))
        });
        let (is_refused, number, text) = FAKE.with(|fake| {
            let name = fake.names.borrow()[id as usize].clone();
            let mut numbers = fake.numbers.borrow_mut();
            let mut number = numbers.iter_mut().find(|(what, _)| *what == name).map(|(_, number)| number);
            // A tag is asked for by its key, and its key and value by its number, as in "Value#2".
            let asked = key.filter(|_| name == "Item").unwrap_or(name.clone());
            let numbered = args.first().map(|n| format!("{asked}#{n}"));
            let said = |wanted: &str| fake.texts.get().iter().find(|(what, _)| *what == wanted);
            let text = numbered.and_then(|n| said(&n)).or_else(|| said(&asked)).map(|(_, text)| text.encode_utf16().collect::<Vec<u16>>());
            let mut calls = fake.calls.borrow_mut();
            let before = calls.iter().filter(|call| call.0.trim_end_matches('=') == name).count();
            let is_refused = fake.refuses.get().is_some_and(|(what, from)| what == name && before >= from);
            if let (Some(number), true, false) = (&mut number, is_put, is_refused) {
                **number = args[0] as i32;
            }
            let number = number.copied();
            calls.push((if is_put { name + "=" } else { name }, args));
            (is_refused, number, text)
        });
        if !to.is_null() {
            ((*to).vt, (*to).data[0]) = match (number, text) {
                (Some(number), _) => (VT_I4, u64::from(number as u32)),
                (_, Some(text)) => (VT_BSTR, mock_alloc_bstr(text.as_ptr(), text.len() as u32) as u64),
                _ => (VT_DISPATCH, this as u64),
            };
        }
        if is_refused { -2147467259 } else { 0 }
    }

    /// Draws into the fake one, and gives back the calls and what was refused.
    fn drawn(pieces: &[Piece], k: f64, refuses: Option<(&'static str, usize)>) -> (Vec<(String, Vec<f64>)>, Result<Option<String>, String>) {
        with_fake(refuses, &[], |shapes| draw(shapes, pieces, k).map(|(_, refused)| refused.map(|err| err.to_string())).map_err(|err| err.to_string()))
    }

    /// Does something with the fake one, and gives back the calls and what came out.
    pub(crate) fn with_fake<T>(refuses: Option<(&'static str, usize)>, numbers: &'static [(&'static str, i32)], run: impl FnOnce(&ComDispatch) -> T) -> (Vec<(String, Vec<f64>)>, T) {
        static VTBL: IDispatchVtbl =
            IDispatchVtbl { query_interface: query, add_ref: count, release: count, get_type_info_count: no_info_count, get_type_info: no_info, get_ids_of_names: id_of, invoke };
        unsafe extern "C" fn clear(_: *mut c_void) -> i32 {
            0
        }
        unsafe extern "C" fn array(_: u16, _: i32, _: u32) -> *mut c_void {
            8 as *mut c_void
        }
        unsafe extern "C" fn table(_: u16, _: u32, _: *const [u32; 2]) -> *mut c_void {
            8 as *mut c_void
        }
        unsafe extern "C" fn put(_: *mut c_void, _: *const i32, _: *const c_void) -> i32 {
            0
        }
        let ops = VariantOps {
            sys_alloc_string_len: mock_alloc_bstr,
            sys_free_string: mock_free_bstr,
            sys_string_len: mock_bstr_len,
            variant_clear: mock_variant_clear,
            safe_array_create_vector: Some(array),
            safe_array_create: Some(table),
            safe_array_put_element: Some(put),
            safe_array_destroy: Some(clear),
        };
        let mut object: *const IDispatchVtbl = &VTBL;
        let fake = unsafe { ComDispatch::acquire_from_borrowed(&mut object as *mut _ as *mut c_void, ops) }.unwrap();
        FAKE.with(|fake| {
            fake.refuses.set(refuses);
            fake.numbers.replace(numbers.to_vec());
            fake.texts.set(&[]);
        });
        let result = run(&fake);
        FAKE.with(|fake| {
            fake.names.take();
            (fake.calls.take(), result)
        })
    }

    /// From now on it answers this.
    pub(crate) fn fake_says(numbers: &'static [(&'static str, i32)], texts: &'static [(&'static str, &'static str)]) {
        FAKE.with(|fake| {
            fake.numbers.replace(numbers.to_vec());
            fake.texts.set(texts);
        });
    }

    /// From now on it refuses this.
    pub(crate) fn fake_refuses(what: &'static str) {
        FAKE.with(|fake| fake.refuses.set(Some((what, 0))));
    }

    pub(crate) fn fake_host(app: &ComDispatch) -> MacPowerPointHost {
        MacPowerPointHost::new(app.clone(), PowerPointFrameworks { loaded_names: Vec::new(), com_base: None, ole: None, ole_auto: None, type_libs: Vec::new() })
    }

    pub(crate) fn times(calls: &[(String, Vec<f64>)], name: &str) -> usize {
        calls.iter().filter(|call| call.0 == name).count()
    }

    #[test]
    fn every_drawing_is_one_group_made_with_few_calls() {
        for (look, most) in [(Look::SLATE, 660), (Look::CRIMSON, 260), (Look::GARNET, 420), (Look::HOUSE, 800), (Look::DEEP_BLUE, 400), (Look::FOREST, 250)] {
            for page in PAGES {
                let pieces = drawing(look.style(), page, 960.0);
                let (calls, result) = drawn(&pieces, 1.0, None);
                println!("{:10} {page:?}: {} pieces, {} calls", look.id(), pieces.len(), calls.len());
                assert_eq!(result, Ok(None));
                assert!(calls.len() <= most, "{} {page:?}: {}", look.id(), calls.len());
                assert_eq!(times(&calls, "AddShape") + times(&calls, "ConvertToShape"), pieces.len());
                assert_eq!([times(&calls, "Range"), times(&calls, "Group")], [1, 1]);
            }
        }
    }

    #[test]
    fn whatever_is_refused_there_is_a_drawing_and_one_line_for_the_log() {
        for (look, page) in Look::ALL.into_iter().flat_map(|look| PAGES.map(|page| (look, page))) {
            let pieces = drawing(look.style(), page, 720.0);
            let (calls, _) = drawn(&pieces, 1.0, None);
            let used = ["AddShape", "Adjustments", "Item", "BuildFreeform", "AddNodes", "ConvertToShape", "Name", "Fill", "Line", "Visible", "Weight", "ForeColor", "Color", "RGB", "TwoColorGradient", "GradientAngle", "GradientStops", "Insert", "Transparency", "Shadow", "Range", "Group", "AlternativeText", "ZOrder"];
            assert!(calls.iter().all(|call| used.contains(&call.0.trim_end_matches('='))), "{calls:?}");
            for what in used {
                let there = times(&calls, what) + times(&calls, &format!("{what}="));
                // From the start on, or from somewhere in the middle.
                for from in [0, 1, there / 2, there.saturating_sub(1)].into_iter().filter(|from| *from < there) {
                    match drawn(&pieces, 1.0, Some((what, from))).1 {
                        Ok(refused) => assert!(refused.is_some_and(|err| err.contains(what)), "{} {page:?} without {what}", look.id()),
                        // Not a single piece can be made then.
                        Err(err) => assert!(from <= 1 && err.contains(what), "{} {page:?} without {what} from {from}: {err}", look.id()),
                    }
                }
            }
            for what in ["TwoColorGradient", "GradientAngle", "GradientStops", "Insert", "Range", "Group", "Shadow", "AlternativeText", "ZOrder"] {
                assert!(drawn(&pieces, 1.0, Some((what, 0))).1.is_ok(), "{} {page:?} without {what}", look.id());
            }
        }
    }

    #[test]
    fn a_refused_gradient_becomes_its_middle_color() {
        let stops = vec![Stop { at: 0.0, rgb: 0x000000, transparency: 0.0 }, Stop { at: 0.25, rgb: 0x204060, transparency: 0.2 }, Stop { at: 0.75, rgb: 0x406080, transparency: 0.4 }, Stop { at: 1.0, rgb: 0xFFFFFF, transparency: 0.0 }];
        let piece = Piece { shape: Shape::Oval, at: [10.0, 20.0, 30.0, 40.0], paint: Paint::Gradient { angle: 45.0, stops } };
        let (calls, _) = drawn(&[piece.clone()], 0.75, None);
        let has = |calls: &[(String, Vec<f64>)], name: &str, args: &[f64]| calls.iter().any(|call| call.0 == name && call.1.iter().zip(args).all(|(a, b)| (a - b).abs() < 1e-6) && call.1.len() == args.len());
        assert!(has(&calls, "AddShape", &[9.0, 7.5, 15.0, 22.5, 30.0]), "{calls:?}");
        assert!(has(&calls, "TwoColorGradient", &[1.0, 1.0]) && has(&calls, "GradientAngle=", &[45.0]));
        let made = calls.iter().position(|call| call.0 == "TwoColorGradient").unwrap();
        assert!(has(&calls[made..], "RGB=", &[0.0]) && has(&calls[made..], "RGB=", &[f64::from(0xFFFFFF)]), "PowerPoint forgets a second color it gets before: {calls:?}");
        assert!(has(&calls, "Insert", &[f64::from(0x604020), 0.25, 0.2]) && has(&calls, "Insert", &[f64::from(0x806040), 0.75, 0.4]));
        let (calls, result) = drawn(&[piece], 1.0, Some(("Insert", 1)));
        assert!(result.unwrap().unwrap().contains("Insert"));
        let solid = calls.iter().position(|call| call.0 == "Solid").unwrap();
        assert!(has(&calls[solid..], "RGB=", &[f64::from(0x705030)]) && has(&calls[solid..], "Transparency=", &[0.3]), "{calls:?}");
    }

    #[test]
    fn a_path_is_drawn_step_by_step_and_closed() {
        let steps = vec![[(0.0, 0.0); 3], [(10.0, 0.0); 3], [(10.0, 5.0), (5.0, 10.0), (0.0, 10.0)]];
        let nodes = |is_closed: bool| {
            let shape = Shape::Path { steps: steps.clone(), is_closed };
            let (calls, _) = drawn(&[Piece { shape, at: [0.0, 0.0, 10.0, 10.0], paint: Paint::Plain(0) }], 2.0, None);
            calls.into_iter().filter(|call| ["BuildFreeform", "AddNodes"].contains(&call.0.as_str())).map(|call| call.1).collect::<Vec<_>>()
        };
        let open = [vec![1.0, 0.0, 0.0], vec![0.0, 0.0, 20.0, 0.0], vec![1.0, 1.0, 20.0, 10.0, 10.0, 20.0, 0.0, 20.0]];
        assert_eq!(nodes(false), open);
        assert_eq!(nodes(true), [&open[..], &[vec![0.0, 0.0, 0.0, 0.0]]].concat());
    }

    #[test]
    fn empty_steps_and_stops_do_not_panic() {
        with_fake(None, &[], |fake| {
            assert!(matches!(free_shape(fake, &[], false, 1.0), Err(HostError::InvalidArgument(_))));
            assert!(shade(fake, 90.0, &[]).is_ok());
            assert!(shade(fake, 90.0, &[Stop { at: 0.0, rgb: 0x112233, transparency: 0.0 }]).is_ok());
        });
    }
}
