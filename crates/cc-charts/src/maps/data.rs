//! The maps that come with the plugin: real borders from Natural Earth (public domain), and the names to find an area by.
//! The files are made by `docs/sketches/maps/pack.mjs`.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

pub type Point = (f64, f64);
pub type Ring = Vec<Point>;

/// What can be put on a slide, in the order of the panel.
pub const PLACES: [(&str, Section, &str); 5] = [
    ("world", Section::Countries, include_str!("../../data/maps/world.json")),
    ("europe", Section::Countries, include_str!("../../data/maps/europe.json")),
    ("spain", Section::Regions, include_str!("../../data/maps/spain.json")),
    ("germany", Section::Regions, include_str!("../../data/maps/germany.json")),
    ("united_states", Section::Regions, include_str!("../../data/maps/united_states.json")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Countries,
    Regions,
}

/// One map as it is stored: every border once, also where two areas share it.
#[derive(Deserialize)]
struct Stored {
    title: String,
    size: [f64; 2],
    boxes: Vec<[f64; 4]>,
    plans: Vec<BTreeMap<String, [i32; 2]>>,
    areas: Vec<StoredArea>,
    borders: Vec<Vec<i32>>,
}

#[derive(Deserialize)]
struct StoredArea {
    code: String,
    names: Vec<String>,
    rings: Vec<Vec<i32>>,
    near: usize,
}

pub struct Area {
    /// Two letters for a country. It always finds the area.
    pub code: String,
    /// The first one is shown.
    pub names: Vec<String>,
    /// Outlines, largest first, without the first point again at the end. Every one is a shape of its own on the slide.
    pub rings: Vec<Ring>,
    /// PowerPoint cannot cut these out. What lies in them is another area, drawn later ([`Atlas::order`]).
    pub holes: Vec<Ring>,
    /// So many of the rings belong to it when it is sized by a number; the rest lies on another continent or far out in the sea.
    pub near: usize,
}

pub struct Atlas {
    pub title: String,
    /// The frame the points are in.
    pub size: Point,
    /// Frames around what is not in its real place: left, top, width, height.
    pub boxes: Vec<[f64; 4]>,
    /// Places for tiles by code: column and row. The first plan that has all areas is the one to use.
    pub plans: Vec<BTreeMap<String, [i32; 2]>>,
    pub areas: Vec<Area>,
    /// Pairs of areas with a border in common, the smaller number first.
    pub neighbors: Vec<(usize, usize)>,
    /// The tiles of a map that has no plan, once they are needed.
    pub(crate) own_plan: OnceLock<Vec<[i32; 2]>>,
    by_name: HashMap<String, usize>,
}

/// None for a map this version does not have.
pub fn atlas(id: &str) -> Option<&'static Atlas> {
    static READ: [OnceLock<Atlas>; PLACES.len()] = [const { OnceLock::new() }; PLACES.len()];
    let i = PLACES.iter().position(|p| p.0 == id)?;
    Some(READ[i].get_or_init(|| {
        let mut atlas = Atlas::read(PLACES[i].2);
        if id == "united_states" {
            let row = |(y, codes): (usize, &&str)| codes.split(' ').enumerate().filter(|c| c.1 != "..").map(|(x, code)| (code.to_string(), [x as i32, y as i32])).collect::<Vec<_>>();
            atlas.plans.push(STATES.iter().enumerate().flat_map(row).collect());
        }
        atlas
    }))
}

/// The states as tiles, the way Americans know them.
const STATES: [&str; 8] = [
    ".. .. .. .. .. .. .. .. .. .. ME",
    ".. .. .. .. .. WI .. .. .. VT NH",
    "WA ID MT ND MN IL MI .. NY MA ..",
    "OR NV WY SD IA IN OH PA NJ CT RI",
    "CA UT CO NE MO KY WV VA MD DE ..",
    ".. AZ NM KS AR TN NC SC DC .. ..",
    ".. .. .. OK LA MS AL GA .. .. ..",
    "AK HI .. TX .. .. .. .. FL .. ..",
];

/// Twice the area inside of a ring, with a sign that says which way round it runs.
pub(crate) fn turn(ring: &Ring) -> f64 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}

/// A name as it is compared: small letters, no accents, no dots, `&` and `St.` in words.
pub fn plain(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ñ' => out.push('n'),
            'ç' => out.push('c'),
            'ß' => out.push_str("ss"),
            '&' => out.push_str("and"),
            c if c.is_alphanumeric() => out.push(c),
            '-' | ' ' | '\u{a0}' | '/' | ',' | '(' if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    let words = out.split(' ').filter(|w| !w.is_empty()).map(|w| if w == "st" { "saint" } else { w });
    words.collect::<Vec<_>>().join(" ")
}

impl Atlas {
    fn read(text: &str) -> Self {
        let stored: Stored = serde_json::from_str(text).expect("a map of the plugin");
        let border = |steps: &Vec<i32>| -> Ring {
            let (mut x, mut y) = (0, 0);
            let step = |s: &[i32]| {
                (x, y) = (x + s[0], y + s[1]);
                (f64::from(x) / 100.0, f64::from(y) / 100.0)
            };
            steps.chunks_exact(2).map(step).collect()
        };
        let borders: Vec<Ring> = stored.borders.iter().map(border).collect();
        let mut sides: Vec<Vec<usize>> = vec![Vec::new(); borders.len()];
        let areas: Vec<Area> = stored.areas.into_iter().enumerate().map(|(i, area)| {
            let ring = |parts: Vec<i32>| {
                let mut out = Ring::new();
                for part in parts {
                    let id = if part < 0 { !part } else { part } as usize;
                    if !sides[id].contains(&i) {
                        sides[id].push(i);
                    }
                    let points: Box<dyn Iterator<Item = &Point>> = if part < 0 { Box::new(borders[id].iter().rev()) } else { Box::new(borders[id].iter()) };
                    out.extend(points.skip(usize::from(!out.is_empty())));
                }
                out.pop();
                out
            };
            let all: Vec<Ring> = area.rings.into_iter().map(ring).collect();
            // A hole runs the other way round than the outlines, and the largest ring is never one.
            let is_outline = |r: &Ring| (turn(r) > 0.0) == (turn(&all[0]) > 0.0);
            let near = all[..area.near].iter().filter(|r| is_outline(r)).count();
            let (rings, holes) = all.iter().cloned().partition(is_outline);
            Area { rings, holes, code: area.code, names: area.names, near }
        }).collect();
        let mut neighbors: Vec<(usize, usize)> = sides.into_iter().filter(|s| s.len() == 2).map(|s| (s[0].min(s[1]), s[0].max(s[1]))).collect();
        neighbors.sort_unstable();
        neighbors.dedup();
        // A code always finds its own area, also where another one has it as a name.
        let mut by_name = HashMap::new();
        for (i, area) in areas.iter().enumerate() {
            by_name.insert(plain(&area.code), i);
        }
        for (i, area) in areas.iter().enumerate() {
            for name in &area.names {
                by_name.entry(plain(name)).or_insert(i);
            }
        }
        Atlas { title: stored.title, size: (stored.size[0], stored.size[1]), boxes: stored.boxes, plans: stored.plans, areas, neighbors, own_plan: OnceLock::new(), by_name }
    }

    /// The order in which areas are drawn: one that lies in the hole of another one comes after it.
    pub fn order(&self) -> Vec<usize> {
        let mut out: Vec<usize> = (0..self.areas.len()).collect();
        out.sort_by_key(|i| self.areas[*i].holes.is_empty());
        out
    }

    /// The area with this name or code.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.by_name.get(&plain(name)).copied()
    }

    /// The one area that was probably meant: a slip or two of the keys, or the begin of just one name.
    pub fn suggest(&self, name: &str) -> Option<usize> {
        let name = plain(name);
        if name.chars().count() < 4 {
            return None;
        }
        let only = |found: Vec<usize>| found.first().copied().filter(|first| found.iter().all(|i| i == first));
        let near = |most: usize| only(self.by_name.iter().filter(|(n, _)| n.chars().count() > 3 && slips(n, &name) <= most).map(|(_, i)| *i).collect());
        let longer = || only(self.by_name.iter().filter(|(n, _)| n.starts_with(&name)).map(|(_, i)| *i).collect());
        near(1).or_else(longer).or_else(|| if name.chars().count() > 6 { near(2) } else { None })
    }
}

/// How many letters are wrong, missing, too many or swapped with the next one.
fn slips(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 2 {
        return 3;
    }
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut least = (rows[i - 1][j] + 1).min(row[j - 1] + 1).min(rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(place: &str, typed: &str) -> Option<&'static str> {
        let atlas = atlas(place).unwrap();
        atlas.find(typed).map(|i| atlas.areas[i].names[0].as_str())
    }

    #[test]
    fn every_map_reads_and_every_name_finds_its_own_area() {
        for (id, ..) in PLACES {
            let atlas = atlas(id).unwrap();
            assert!(atlas.areas.len() > 15 && !atlas.neighbors.is_empty(), "{id}");
            for (i, area) in atlas.areas.iter().enumerate() {
                assert!(area.near >= 1 && area.near <= area.rings.len(), "{id} {}", area.code);
                assert!(area.rings.iter().all(|r| r.len() > 2), "{id} {}", area.code);
                assert_eq!(atlas.find(&area.code), Some(i), "{id} {}", area.code);
                assert_eq!(atlas.find(&area.names[0]), Some(i), "{id} {}", area.names[0]);
            }
            for plan in &atlas.plans {
                let mut places: Vec<_> = plan.values().collect();
                places.sort();
                places.dedup();
                assert_eq!(places.len(), plan.len(), "{id}: two tiles in one place");
                assert!(plan.keys().all(|code| atlas.find(code).is_some()), "{id}");
            }
        }
        assert!(atlas("atlantis").is_none());
    }

    #[test]
    fn what_lies_in_a_hole_is_drawn_after_what_is_around_it() {
        let mut found = Vec::new();
        for (id, ..) in PLACES {
            let atlas = atlas(id).unwrap();
            let order = atlas.order();
            for (at, i) in order.iter().enumerate() {
                for hole in &atlas.areas[*i].holes {
                    let sorted = |r: &Ring| {
                        let mut r = r.clone();
                        r.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
                        r
                    };
                    let is_off = hole.iter().all(|p| p.0 > atlas.size.0);
                    let filler = order[at + 1..].iter().find(|o| atlas.areas[**o].rings.iter().any(|r| sorted(r) == sorted(hole)));
                    assert!(is_off || filler.is_some(), "{id} {}", atlas.areas[*i].code);
                    found.push(format!("{id} {} {}", atlas.areas[*i].code, filler.map_or("off the map", |o| &atlas.areas[*o].code)));
                }
            }
        }
        found.sort();
        assert_eq!(found, ["europe IT SM", "europe KZ off the map", "germany BB BE", "germany NI HB", "spain PV CL", "world KG UZ", "world ZA LS"]);
    }

    #[test]
    fn neighbors_are_the_ones_on_the_ground() {
        let europe = atlas("europe").unwrap();
        let next = |a: &str, b: &str| {
            let (a, b) = (europe.find(a).unwrap(), europe.find(b).unwrap());
            europe.neighbors.contains(&(a.min(b), a.max(b)))
        };
        assert!(next("FR", "ES") && next("DE", "PL") && next("PT", "ES"));
        assert!(!next("FR", "PT") && !next("GB", "FR"));
    }

    #[test]
    fn names_are_found_the_way_people_write_them() {
        for (typed, shown) in [("uk", "United Kingdom"), ("U.K.", "United Kingdom"), ("Türkiye", "Turkey"), ("CZECH REPUBLIC", "Czechia"), ("Korea, Rep.", "South Korea"), ("Cote d'Ivoire", "Côte d'Ivoire"), (" Bosnia & Herzegovina ", "Bosnia and Herz."), ("USA", "United States"), ("AUS", "Australia"), ("St. Lucia", "Saint Lucia"), ("DRC", "DR Congo")] {
            assert_eq!(name("world", typed), Some(shown), "{typed}");
        }
        assert_eq!(name("spain", "cataluna"), Some("Catalonia"));
        assert_eq!(name("spain", "Comunidad Valenciana"), Some("Valencia"));
        assert_eq!(name("germany", "NRW"), None);
        assert_eq!(name("united_states", "Georgia"), Some("Georgia"));
        assert_eq!(name("united_states", "WA"), Some("Washington"));
        assert_eq!(name("world", "Nordics"), None);
        assert_eq!(name("world", ""), None);
    }

    #[test]
    fn a_slip_gets_one_suggestion_and_a_guess_gets_none() {
        let world = atlas("world").unwrap();
        let meant = |typed: &str| world.suggest(typed).map(|i| world.areas[i].names[0].as_str());
        assert_eq!(meant("Switzerlnd"), Some("Switzerland"));
        assert_eq!(meant("Gernamy"), Some("Germany"));
        assert_eq!(meant("Portugall"), Some("Portugal"));
        assert_eq!(meant("Luxemb"), Some("Luxembourg"));
        // Between two, or like none.
        for typed in ["Nordics", "Austrlia or so", "Guin", "Xy", "EMEA", "Total"] {
            assert_eq!(meant(typed), None, "{typed}");
        }
    }
}
