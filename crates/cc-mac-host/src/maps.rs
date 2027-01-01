//! Maps: what the panel *Map* and the row over a selected map show, and a new map on the slide.

use crate::host::MacPowerPointHost;
use crate::{hint, overlay_bridge};
use cc_charts::maps::data::{atlas, Ring, Section, PLACES};
use cc_charts::maps::{preview, starter, starter_title, MapView};
use cc_charts::sequence::{ChartOption, SequenceChartKind, SequenceChartModel};
use cc_office_com::HostError;
use serde::Serialize;

/// Outlines, and how strong their color is: 0 has no number, 1 to 5 from pale to strong.
pub(crate) type Picture = Vec<(Vec<Ring>, u8)>;

const VIEWS: [MapView; 3] = [MapView::Map, MapView::Tiles, MapView::Size];

/// One map of the panel.
#[derive(Serialize)]
struct Tile {
    id: &'static str,
    title: &'static str,
    section: Section,
    /// The names of each area on it, to find the map by. The first one is shown.
    names: Vec<&'static [String]>,
    picture: Picture,
}

/// The maps of the panel, in its order.
pub(crate) fn list() -> impl Serialize {
    let tile = |(id, section, _)| {
        let atlas = atlas(id).expect("a map of the plugin");
        let names = atlas.areas.iter().map(|area| &area.names[..]).collect();
        Tile { id, title: &atlas.title, section, names, picture: small(id, MapView::Map, false, 128.0, 76.0) }
    };
    PLACES.into_iter().map(tile).collect::<Vec<_>>()
}

/// A tenth of a point is more than the eye sees, and keeps the answer short.
fn small(place: &str, view: MapView, circles: bool, w: f64, h: f64) -> Picture {
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let mut picture = preview(place, view, circles, w, h);
    for point in picture.iter_mut().flat_map(|(rings, _)| rings).flatten() {
        *point = (tenth(point.0), tenth(point.1));
    }
    picture
}

/// The selected map in every way it can be drawn.
pub(crate) fn faces(model: &SequenceChartModel) -> Vec<Picture> {
    VIEWS.map(|view| small(&model.map.place, view, model.map.has_circles(), 72.0, 40.0)).into()
}

pub(crate) fn options(model: &SequenceChartModel) -> Vec<ChartOption> {
    let selected = VIEWS.iter().position(|view| *view == model.map.view).unwrap_or(0);
    let mut out = vec![ChartOption { id: "map_view", tip: "How the map is drawn", choices: vec!["Map", "Tiles", "By Size"], selected }];
    if model.map.view == MapView::Size {
        out.push(ChartOption { id: "map_shape", tip: "What grows with the number", choices: vec!["True Shape", "Circles"], selected: model.map.has_circles().into() });
    }
    out
}

pub(crate) fn set_option(model: &mut SequenceChartModel, id: &str, choice: usize) {
    match (id, VIEWS.get(choice)) {
        ("map_view", Some(view)) => model.map.view = *view,
        ("map_shape", _) => model.map.circles = Some(choice == 1),
        _ => {}
    }
}

impl MacPowerPointHost {
    /// Puts a map on the slide and opens its sheet.
    pub(crate) fn insert_map(&self, place: &str) -> Result<(), HostError> {
        atlas(place).ok_or_else(|| hint("This map is not known here."))?;
        let (_, frame_id) = self.insert_chart(SequenceChartKind::Map, None, |model| {
            (model.map.place, model.title) = (place.into(), starter_title(place).into());
            starter(place)
        })?;
        // 0 is the slide in view.
        overlay_bridge::open_datasheet(0, frame_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::tests::chart;

    #[test]
    fn the_panel_gets_every_map_with_a_picture_and_the_names_it_is_found_by() {
        let maps = serde_json::to_value(list()).unwrap();
        let of = |id: &str| maps.as_array().unwrap().iter().find(|map| map["id"] == id).unwrap();
        assert_eq!((maps.as_array().unwrap().len(), &of("europe")["section"], &of("spain")["section"]), (PLACES.len(), &"countries".into(), &"regions".into()));
        assert!(of("germany")["names"].as_array().unwrap().iter().any(|names| names.as_array().unwrap().contains(&"Bavaria".into())));
        assert!(maps.to_string().len() < 600_000, "{}", maps.to_string().len());
        // For the pictures of the Swift side.
        if let Ok(folder) = std::env::var("CC_MAPS_JSON") {
            std::fs::write(format!("{folder}/maps.json"), maps.to_string()).unwrap();
        }
    }

    #[test]
    fn the_row_offers_shapes_or_circles_only_for_a_map_by_size() {
        let mut model = chart(SequenceChartKind::Map);
        model.map.place = "world".into();
        assert_eq!(options(&model).len(), 1);
        set_option(&mut model, "map_view", 2);
        let shape = &options(&model)[1];
        assert_eq!((model.map.view, shape.choices[shape.selected]), (MapView::Size, "Circles"), "what fits the world");
        set_option(&mut model, "map_shape", 0);
        assert_eq!(options(&model)[1].selected, 0);
        let before = model.clone();
        set_option(&mut model, "map_view", 3);
        set_option(&mut model, "range", 0);
        assert_eq!(model, before);
        for (id, ..) in PLACES {
            (model.map.place, model.map.circles) = (id.into(), None);
            let seen = serde_json::json!({ "options": options(&model), "faces": faces(&model) });
            assert!(faces(&model).iter().all(|picture| picture.len() > 10), "{id}");
            assert!(seen.to_string().len() < 150_000, "{id}: {}", seen.to_string().len());
            if let Ok(folder) = std::env::var("CC_MAPS_JSON") {
                std::fs::write(format!("{folder}/{id}.json"), seen.to_string()).unwrap();
            }
        }
    }
}
