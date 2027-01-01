//! Pictures of the maps, for looking at them without PowerPoint, and how long each took:
//! `cargo run --release --offline -p cc-charts --example maps -- <folder> [part of a name]`

use cc_charts::highlight::Highlight;
use cc_charts::maps::{self, data::atlas, MapView};
use cc_charts::sequence::{compile_sequence_chart, extract_series_from_datasheet, CompiledSequenceChart, CompiledShapeKind, SequenceChartKind, SequenceChartModel, SequenceData, SequenceSeriesData};
use cc_charts::style::Look;
use cc_datasheet::EvalValue;
use cc_ooxml::persistence::RectPtBaseline;
use std::fmt::Write;
use std::time::Instant;

fn svg(chart: &CompiledSequenceChart, ground: u32) -> String {
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"960\" height=\"540\" viewBox=\"0 0 960 540\" font-family=\"'Helvetica Neue',Helvetica,Arial,sans-serif\"><rect width=\"960\" height=\"540\" fill=\"#{ground:06X}\"/>");
    for s in chart.fallback_geometry_shapes.iter().chain(&chart.overlay_shapes) {
        let b = s.bounds_pt;
        let paint = |rgb: Option<u32>| rgb.map_or("none".into(), |rgb| format!("#{rgb:06X}"));
        let look = format!("fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\"", paint(s.fill_rgb), paint(s.line_rgb.filter(|_| s.line_weight_pt > 0.0)), s.line_weight_pt);
        if let Some((x1, y1, x2, y2)) = s.line_endpoints {
            write!(out, "<line x1=\"{x1:.2}\" y1=\"{y1:.2}\" x2=\"{x2:.2}\" y2=\"{y2:.2}\" {look}/>").unwrap();
        } else if !s.rings.is_empty() {
            let ring = |r: &Vec<(f64, f64)>| r.iter().map(|p| format!("{:.2} {:.2}", p.0, p.1)).collect::<Vec<_>>().join("L");
            // As on a slide: one shape for each ring, in this order.
            s.rings.iter().for_each(|r| write!(out, "<path d=\"M{}Z\" {look}/>", ring(r)).unwrap());
        } else if s.kind == CompiledShapeKind::Oval {
            write!(out, "<ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" {look}/>", b.left + b.width / 2.0, b.top + b.height / 2.0, b.width / 2.0, b.height / 2.0).unwrap();
        } else if s.text.is_none() {
            write!(out, "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" {look}/>", b.left, b.top, b.width, b.height).unwrap();
        }
        let Some(text) = &s.text else { continue };
        let (x, anchor) = match s.align {
            1 => (b.left, "start"),
            3 => (b.left + b.width, "end"),
            _ => (b.left + b.width / 2.0, "middle"),
        };
        let lines: Vec<&str> = text.split('\r').collect();
        let quiet = s.quiet_from.map_or(usize::MAX, |q| q.0);
        let is_strong = s.bold || s.font.is_some();
        let mut at = 0;
        for (i, line) in lines.iter().enumerate() {
            let y = b.top + b.height / 2.0 + s.font_size_pt * (0.35 + 1.2 * (i as f64 - (lines.len() - 1) as f64 / 2.0));
            let cut = quiet.saturating_sub(at).min(line.chars().count());
            let (a, z): (String, String) = (line.chars().take(cut).collect(), line.chars().skip(cut).collect());
            let safe = |t: &str| t.replace('&', "&amp;");
            write!(out, "<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{:.2}\" text-anchor=\"{anchor}\" xml:space=\"preserve\" fill=\"{}\"><tspan font-weight=\"{}\">{}</tspan><tspan>{}</tspan></text>", s.font_size_pt, paint(s.text_rgb), if is_strong { 700 } else { 400 }, safe(&a), safe(&z)).unwrap();
            at += line.chars().count() + 1;
        }
    }
    out + "</svg>"
}

/// One more column of made-up numbers, and every area of the map that is shown on its tiles.
fn many(place: &str) -> SequenceData {
    let atlas = atlas(place).unwrap();
    let all: Vec<_> = atlas.areas.iter().filter(|a| atlas.plans.first().is_none_or(|p| p.contains_key(&a.code))).collect();
    let numbers = |i: usize| (((i * 37) % 89 + 3) as f64, ((i * 7919) % 211) as f64 / 211.0);
    let rows = all.iter().enumerate().map(|(i, a)| (a.names[0].clone(), numbers(i).0, (numbers(i).1.powi(4) * 300.0 + 2.0).round()));
    let mut data = SequenceData { categories: vec!["GDP per person, thousand dollars".into(), "people, million".into()], rows: vec![vec![EvalValue::Empty; 3]], ..Default::default() };
    for (name, color, size) in rows {
        data.series_rows.push(data.rows.len());
        data.rows.push(vec![EvalValue::Text(name.clone()), EvalValue::Number(color), EvalValue::Number(size)]);
        data.series.push(SequenceSeriesData { name, values: vec![color, size] });
    }
    data
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = args.first().expect("a folder for the pictures");
    let wanted = args.get(1).map_or("", |s| s);
    let views = [("map", MapView::Map, None), ("tiles", MapView::Tiles, None), ("size", MapView::Size, Some(false)), ("circles", MapView::Size, Some(true))];
    let frames = [("", RectPtBaseline { left: 36.0, top: 96.0, width: 888.0, height: 400.0 }), ("-half", RectPtBaseline { left: 36.0, top: 96.0, width: 432.0, height: 360.0 })];
    for (place, ..) in maps::data::PLACES {
        for (what, view, circles) in views {
            for data_of in ["", "-many", "-words", "-lit"] {
                for (part, frame) in frames {
                    for (shade, look) in [("light", Look::HOUSE), ("dark", Look::SLATE)] {
                        let name = format!("{place}-{what}{}{part}-{shade}", data_of);
                        if !name.contains(wanted) || data_of.len() > 5 && (place != "europe" || !part.is_empty()) || data_of == "-lit" && place != "europe" {
                            continue;
                        }
                        let mut data = if data_of == "-many" { many(place) } else { extract_series_from_datasheet(&maps::starter(place)) };
                        let mut model = SequenceChartModel::new("c", SequenceChartKind::Map, frame);
                        model.start_in(look);
                        model.title = maps::starter_title(place).into();
                        (model.map.place, model.map.view, model.map.circles) = (place.into(), view, circles);
                        if data_of == "-words" {
                            for (i, row) in data.series_rows.clone().into_iter().enumerate() {
                                data.rows[row][1] = EvalValue::Text(["Own office", "Partner", "Planned"][i * 7 % 3].into());
                                data.series[i].values[0] = 0.0;
                            }
                        }
                        if data_of == "-lit" {
                            model.highlight = Some(Highlight::Series(3));
                        }
                        let time = Instant::now();
                        let mut chart = compile_sequence_chart(&model, &data, None);
                        let first = time.elapsed().as_millis();
                        let time = Instant::now();
                        chart = std::hint::black_box(compile_sequence_chart(&model, &data, Some(chart.plot_rect_pt)));
                        println!("{name}: {first} ms, again {} ms, {} without a label", time.elapsed().as_millis(), maps::without_label(&model, &data));
                        std::fs::write(format!("{folder}/{name}.svg"), svg(&chart, model.ground())).unwrap();
                    }
                }
            }
        }
    }
}
