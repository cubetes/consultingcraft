//! Example numbers for a new map, plainly made up.

use super::data::{atlas, PLACES};
use cc_datasheet::Datasheet;

const EUROPE: [(&str, u32); 30] = [
    ("DE", 90), ("FR", 70), ("GB", 65), ("IT", 55), ("ES", 50), ("NL", 45), ("PL", 40), ("SE", 40), ("CH", 60), ("AT", 30), ("BE", 35), ("NO", 45), ("DK", 30), ("FI", 25), ("IE", 35),
    ("PT", 20), ("CZ", 20), ("RO", 15), ("GR", 15), ("HU", 15), ("SK", 10), ("BG", 5), ("HR", 10), ("SI", 5), ("LT", 10), ("LV", 5), ("EE", 5), ("LU", 10), ("CY", 5), ("MT", 5),
];
const WORLD: [(&str, u32); 30] = [
    ("US", 90), ("CN", 80), ("JP", 60), ("DE", 55), ("IN", 50), ("GB", 45), ("FR", 40), ("BR", 35), ("CA", 35), ("AU", 30), ("KR", 30), ("IT", 30), ("ES", 25), ("MX", 25), ("ID", 20),
    ("TR", 20), ("SA", 20), ("ZA", 15), ("NG", 15), ("AR", 10), ("PL", 15), ("SE", 15), ("EG", 10), ("CO", 10), ("CL", 5), ("KE", 5), ("VN", 10), ("TH", 10), ("KZ", 5), ("MA", 5),
];
const REGIONS: [u32; 11] = [40, 15, 60, 25, 10, 80, 30, 5, 50, 20, 35];

pub fn starter_title(place: &str) -> &'static str {
    if matches!(place, "world" | "europe") { "Sales by country (made-up numbers)" } else { "Sales by region (made-up numbers)" }
}

/// The sheet of a new map of one of [`PLACES`].
pub fn starter(place: &str) -> Datasheet {
    let atlas = atlas(place).or_else(|| atlas(PLACES[0].0)).expect("the maps of the plugin");
    let known = match place {
        "europe" => &EUROPE[..],
        "spain" | "germany" | "united_states" => &[],
        _ => &WORLD[..],
    };
    let named = known.iter().filter_map(|(code, v)| Some((&atlas.areas[atlas.find(code)?], *v)));
    let mut rows: Vec<(&str, u32)> = named.map(|(a, v)| (&*a.names[0], v)).collect();
    if rows.is_empty() {
        rows = atlas.areas.iter().zip(REGIONS.iter().cycle()).map(|(a, v)| (&*a.names[0], *v)).collect();
    }
    let mut sheet = Datasheet::new("sheet", rows.len() + 1, 2);
    sheet.set_cell(0, 0, if known.is_empty() { "Region" } else { "Country" });
    sheet.set_cell(0, 1, "Sales");
    for (i, (name, v)) in rows.into_iter().enumerate() {
        sheet.set_cell(i + 1, 0, name);
        sheet.set_cell(i + 1, 1, v.to_string());
    }
    sheet
}
