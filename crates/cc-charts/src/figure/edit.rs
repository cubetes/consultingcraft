//! What the panel can do to the list.

use super::{icons, Colors, Control, Figure, Row, Source, Spot};
use crate::style::Look;
use serde::Deserialize;
use std::collections::BTreeMap;

/// As the panel sends it. Rows count from 0 in the list as it is before the change.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Edit {
    SetCell {
        row: usize,
        column: usize,
        text: String,
    },
    /// The picture of a part, or none.
    SetIcon {
        row: usize,
        icon: Option<String>,
    },
    /// Behind the row `after`, or at the end.
    AddPart {
        after: Option<usize>,
    },
    /// Behind the group of the row `after`, or at the end.
    AddGroup {
        after: Option<usize>,
    },
    /// A heading takes its parts along.
    Delete {
        row: usize,
    },
    /// In front of the row `to`, or at the end when `to` is the number of rows. A heading takes its parts along.
    Move {
        row: usize,
        to: usize,
    },
    Choose {
        id: String,
        value: i32,
    },
    SetWords {
        id: String,
        text: String,
    },
    /// A list from Word or a table from Excel, in place of the whole list.
    Paste {
        text: String,
    },
}

/// The choices that name a part by its number: they stay with their part, or go with it.
const FOLLOWING: [&str; 2] = ["highlight", "pulled"];

impl Figure {
    /// Changes the list, or says in plain words why it cannot. Gives the row to select afterwards.
    pub fn apply(&mut self, edit: &Edit) -> Result<Option<usize>, String> {
        let mut next = self.clone();
        for (i, row) in next.rows.iter_mut().enumerate() {
            row.was = Some(i);
        }
        let parts = self.parts();
        let followed = FOLLOWING.map(|id| {
            let part = usize::try_from(self.choice(id, 0) - 1).ok()?;
            Some((id, parts.get(part).copied()?))
        });
        let mut selected = next.change(edit)?;
        let was: Vec<Option<usize>> = next.rows.iter().map(|r| r.was).collect();
        if !was.iter().copied().eq((0..self.rows.len()).map(Some)) {
            let at = (next.family.kind().hooks.settle)(&mut next, &was, selected.unwrap_or(0));
            selected = selected.map(|_| at.min(next.rows.len().saturating_sub(1)));
        }
        for (id, row) in followed.into_iter().flatten() {
            if matches!(edit, Edit::Choose { id: chosen, .. } if chosen == id) {
                continue;
            }
            let now = next
                .parts()
                .iter()
                .position(|&i| next.rows[i].was == Some(row));
            match now {
                Some(n) => next.choices.insert(id.into(), n as i32 + 1),
                None => next.choices.remove(id),
            };
        }
        for row in &mut next.rows {
            row.was = None;
        }
        *self = next;
        Ok(selected)
    }

    fn change(&mut self, edit: &Edit) -> Result<Option<usize>, String> {
        let gone = || "That row is no longer in the list.".to_string();
        let count = self.rows.len();
        let exists = |row: usize| if row < count { Ok(row) } else { Err(gone()) };
        match edit {
            Edit::SetCell { row, column, text } => {
                let row = exists(*row)?;
                let columns = self.family.columns().len();
                if *column >= columns {
                    return Err("That column is not in the list.".into());
                }
                let cells = &mut self.rows[row].cells;
                cells.resize(cells.len().max(columns), String::new());
                cells[*column] = text.replace("\r\n", "\n").replace(['\r', '\u{b}'], "\n");
                Ok(Some(row))
            }
            Edit::SetIcon { row, icon } => {
                let row = exists(*row)?;
                if self.rows[row].level > 0 {
                    return Err("A group has no icon.".into());
                }
                if icon
                    .as_deref()
                    .is_some_and(|id| icons::position(id).is_none())
                {
                    return Err("There is no such icon.".into());
                }
                self.rows[row].icon.clone_from(icon);
                if icon.is_some() && self.has_icons() && !self.shows_icons() {
                    self.choose("icons", 1)?;
                }
                Ok(Some(row))
            }
            Edit::AddPart { after } => {
                let at = match *after {
                    Some(row) => exists(row)? + 1,
                    None => count,
                };
                self.room_for_a_part()?;
                let row = self.row(0, self.new_name());
                self.rows.insert(at, row);
                if self.shows_icons() {
                    self.give_icon(at);
                }
                Ok(Some(at))
            }
            Edit::AddGroup { after } => {
                let after = after.map(exists).transpose()?;
                if let Some(done) = (self.family.kind().hooks.add_group)(self, after) {
                    return done.map(Some);
                }
                if self.family.levels() == 0 {
                    return Err(format!("A {} has no groups.", self.noun()));
                }
                self.room_for_a_part()?;
                // Behind the innermost group that holds the row; parts before the first heading are a group of their own.
                let mut at = match after {
                    Some(row) => {
                        let head = (0..=row).rev().find(|&i| self.rows[i].level > 0);
                        match head {
                            Some(_) if self.rows[row].level > 0 => self.block_end(row),
                            Some(head) => self.block_end_at(head, 1),
                            None => (row..count)
                                .find(|&i| self.rows[i].level > 0)
                                .unwrap_or(count),
                        }
                    }
                    None => count,
                };
                if self.rows.iter().all(|r| r.level == 0) && count > 0 {
                    let first = self.row(1, "Group 1".into());
                    self.rows.insert(0, first);
                    // All of them belong to it now.
                    at = self.rows.len();
                }
                let number = self.rows.iter().filter(|r| r.level > 0).count() + 1;
                let part = format!("Part {}", self.parts().len() + 1);
                let (heading, part) = (self.row(1, format!("Group {number}")), self.row(0, part));
                self.rows.splice(at..at, [heading, part]);
                if self.shows_icons() {
                    self.give_icon(at + 1);
                }
                Ok(Some(at))
            }
            Edit::Delete { row } => {
                let row = exists(*row)?;
                self.rows.drain(row..self.block_end(row));
                self.enough_parts()?;
                let above = self.drop_empty_headings(row);
                Ok(Some((row - above).min(self.rows.len() - 1)))
            }
            Edit::Move { row, to } => {
                let (row, to) = (exists(*row)?, *to);
                if to > count {
                    return Err(gone());
                }
                let end = self.block_end(row);
                if to >= row && to <= end {
                    return Ok(Some(row));
                }
                let block: Vec<Row> = self.rows.drain(row..end).collect();
                let at = if to > row { to - block.len() } else { to };
                self.rows.splice(at..at, block);
                Ok(Some(at - self.drop_empty_headings(at)))
            }
            Edit::Choose { id, value } => self.choose(id, *value).map(|()| None),
            Edit::SetWords { id, text } => {
                if !self.family.kind().words.contains(&id.as_str()) {
                    return Err("There is no such text field.".into());
                }
                let text = text.replace("\r\n", "\n").replace(['\r', '\u{b}'], "\n");
                if text.is_empty() {
                    self.words.remove(id);
                } else {
                    self.words.insert(id.clone(), text);
                }
                Ok(None)
            }
            Edit::Paste { text } => {
                self.rows = self.pasted(text);
                let parts = self.parts().len();
                let (least, most) = self.family.parts();
                if parts > most {
                    return Err(format!(
                        "The list has {parts} {}s. A {} holds {most} at most.",
                        self.family.kind().part,
                        self.noun()
                    ));
                }
                if parts < least {
                    return self.enough_parts().map(|()| None);
                }
                self.drop_empty_headings(0);
                if self.shows_icons() {
                    self.give_icons();
                }
                Ok(Some(0))
            }
        }
    }

    pub(super) fn shows_icons(&self) -> bool {
        self.choice("icons", 0) == 1
    }

    /// The first icon of the set that no part has yet.
    fn give_icon(&mut self, row: usize) {
        let free = icons::ids().find(|id| self.rows.iter().all(|r| r.icon.as_deref() != Some(*id)));
        self.rows[row].icon = free.map(String::from);
    }

    /// Every part without an icon gets one of its own.
    fn give_icons(&mut self) {
        for row in self.parts() {
            if self.rows[row].icon.is_none() {
                self.give_icon(row);
            }
        }
    }

    /// "Stop 7" for the seventh.
    pub(super) fn new_name(&self) -> String {
        let part = self.family.kind().part;
        let (first, rest) = part.split_at(1);
        format!("{}{rest} {}", first.to_uppercase(), self.parts().len() + 1)
    }

    /// The figure in a sentence, after "A".
    fn noun(&self) -> String {
        let name = self.family.name().to_lowercase();
        // "A cards" reads wrong.
        if name.ends_with('s') {
            format!("diagram of {name}")
        } else {
            name
        }
    }

    pub(super) fn row(&self, level: u8, name: String) -> Row {
        let mut cells = vec![String::new(); self.family.columns().len()];
        cells[self.family.name_column()] = name;
        Row {
            level,
            cells,
            ..Row::default()
        }
    }

    pub(super) fn room_for_a_part(&self) -> Result<(), String> {
        let most = self.family.parts().1;
        if self.parts().len() >= most {
            let part = self.family.kind().part;
            return Err(format!("A {} holds {most} {part}s at most.", self.noun()));
        }
        Ok(())
    }

    fn enough_parts(&self) -> Result<(), String> {
        let least = self.family.parts().0;
        if self.parts().len() < least {
            let part = self.family.kind().part;
            return Err(format!("A {} has at least {least} {part}s.", self.noun()));
        }
        Ok(())
    }

    /// Behind the last row that belongs to this one.
    fn block_end(&self, row: usize) -> usize {
        self.block_end_at(row, self.rows[row].level)
    }

    fn block_end_at(&self, row: usize, level: u8) -> usize {
        (row + 1..self.rows.len())
            .find(|&i| self.rows[i].level >= level.max(1) || level == 0)
            .unwrap_or(self.rows.len())
    }

    /// Headings without parts go away. Gives how many of them stood before the row `at`.
    fn drop_empty_headings(&mut self, at: usize) -> usize {
        let keep: Vec<bool> = (0..self.rows.len())
            .map(|i| {
                self.rows[i].level == 0
                    || self.rows[i + 1..self.block_end(i)]
                        .iter()
                        .any(|r| r.level == 0)
            })
            .collect();
        let above = keep.iter().take(at).filter(|k| !**k).count();
        let mut keep = keep.into_iter();
        self.rows.retain(|_| keep.next().unwrap_or(true));
        above
    }

    /// What is offered under an id, and where it stands. Only the colors on offer depend on a theme.
    pub(super) fn chosen(&self, id: &str) -> Option<(Control, i32)> {
        let style = Look::HOUSE.style();
        let choice = self
            .choices(Colors {
                style,
                ground: style.ground,
            })
            .into_iter()
            .find(|c| c.id == id)?;
        let value = match &choice.control {
            Control::Pick { value, .. }
            | Control::Menu { value, .. }
            | Control::Slide { value, .. }
            | Control::Colors { value, .. } => *value,
            Control::Words { .. } => return None,
        };
        Some((choice.control, value))
    }

    fn choose(&mut self, id: &str, value: i32) -> Result<(), String> {
        let unknown = || "That cannot be chosen.".to_string();
        if let Some(done) = (self.family.kind().hooks.choose)(self, id, value) {
            return done;
        }
        let (control, _) = self.chosen(id).ok_or_else(unknown)?;
        let is_offered = match control {
            Control::Pick { options, .. } | Control::Menu { options, .. } => {
                usize::try_from(value).is_ok_and(|v| v < options.len())
            }
            Control::Slide {
                least, most, step, ..
            } => value >= least && value <= most && (value - least) % step == 0,
            // Another theme may offer more colors than this one.
            Control::Colors { .. } => (0..icons::MOST_TINTS).contains(&value),
            Control::Words { .. } => false,
        };
        if !is_offered {
            return Err(unknown());
        }
        if id == "rings" {
            self.head_for_rings(value);
        }
        let mut usual = self.clone();
        usual.choices.remove(id);
        if usual.chosen(id).is_some_and(|(_, v)| v == value) {
            self.choices.remove(id);
        } else {
            self.choices.insert(id.into(), value);
        }
        if id == "icons" && value == 1 {
            self.give_icons();
        }
        Ok(())
    }

    /// A ring around the parts needs a heading: with too few levels of headings, one goes over everything.
    fn head_for_rings(&mut self, bands: i32) {
        for level in 1..=2 {
            let have = (1..=2)
                .filter(|l| self.rows.iter().any(|r| r.level == *l))
                .count() as i32;
            if have >= bands {
                return;
            }
            if self.rows.iter().any(|r| r.level == level) {
                continue;
            }
            // Over what is there of the lower level.
            let at = if level == 2 {
                0
            } else {
                self.rows
                    .iter()
                    .position(|r| r.level == 2)
                    .map_or(0, |i| i + 1)
            };
            let number = self.rows.iter().filter(|r| r.level > 0).count() + 1;
            let heading = self.row(level, format!("Group {number}"));
            self.rows.insert(at, heading);
        }
    }

    /// The rows of a pasted list or table.
    fn pasted(&self, text: &str) -> Vec<Row> {
        let records: Vec<Vec<String>> = records(text)
            .into_iter()
            .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
            .collect();
        if let Some(rows) = (self.family.kind().hooks.paste)(self, &records) {
            return rows;
        }
        let columns = records
            .iter()
            .map(|r| r.iter().filter(|c| !c.trim().is_empty()).count())
            .max()
            .unwrap_or(0);
        let own = self.family.columns().len();
        if columns >= 3 && own >= 3 {
            let cells = |r: &Vec<String>| {
                (0..own)
                    .map(|i| r.get(i).map_or("", |c| c.trim()).to_string())
                    .collect()
            };
            return records
                .iter()
                .map(|r| Row {
                    cells: cells(r),
                    ..Row::default()
                })
                .collect();
        }
        let part = |name: &str, text: String| {
            let mut row = self.row(0, name.trim().to_string());
            if let Some(cell) = row.cells.get_mut(self.family.name_column() + 1) {
                *cell = text;
            }
            row
        };
        let levels = self.family.levels();
        if columns >= 3 && levels > 0 {
            let mut rows = Vec::new();
            let mut group = String::new();
            for r in &records {
                let cell = |i: usize| r.get(i).map_or("", |c| c.trim());
                if !cell(0).is_empty() && cell(0) != group {
                    group = cell(0).to_string();
                    rows.push(self.row(1, group.clone()));
                }
                if !cell(1).is_empty() || !cell(2).is_empty() {
                    rows.push(part(cell(1), cell(2).to_string()));
                }
            }
            return rows;
        }
        // One or two columns: what stands further in belongs to what stands further out.
        let lines: Vec<(usize, &str, String)> = records
            .iter()
            .map(|r| {
                let mut depth = 0;
                let mut cells = r.iter().map(String::as_str).peekable();
                while cells
                    .peek()
                    .is_some_and(|c| c.trim().is_empty() || is_bullet(c.trim()))
                {
                    depth += if cells.next().is_some_and(|c| c.trim().is_empty()) {
                        100
                    } else {
                        1
                    };
                }
                let first = cells.next().unwrap_or("");
                let tabs = first
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .filter(|&c| c == '\t')
                    .count();
                let spaces = first
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .filter(|&c| c != '\t')
                    .count();
                let mut name = first.trim_start();
                depth += tabs * 100 + if spaces >= 2 { spaces * 2 } else { 0 };
                if let Some((mark, rest)) = name.split_once(' ') {
                    if is_bullet(mark) {
                        depth += 1;
                        name = rest;
                    }
                }
                let rest: Vec<&str> = cells.map(str::trim).filter(|c| !c.is_empty()).collect();
                (depth, name.trim(), rest.join("\n"))
            })
            .collect();
        let mut depths: Vec<usize> = lines.iter().map(|l| l.0).collect();
        depths.sort_unstable();
        depths.dedup();
        let deepest = depths.len().saturating_sub(1).min(usize::from(levels));
        lines
            .into_iter()
            .map(|(depth, name, text)| {
                let rank = depths
                    .iter()
                    .position(|&d| d == depth)
                    .unwrap_or(0)
                    .min(deepest);
                Row {
                    level: (deepest - rank) as u8,
                    ..part(name, text)
                }
            })
            .collect()
    }

    /// Takes over what was typed on the slide. `live` has the text of each shape by its name, with paragraphs that end in
    /// `\r`, and `spots` is the plan they were drawn from. True when the list changed.
    pub fn adopt(&mut self, spots: &[Spot], live: &BTreeMap<String, String>) -> bool {
        let mut taken: Vec<Source> = Vec::new();
        let mut changed = false;
        for spot in spots {
            let (Some(text), Some(now)) = (&spot.text, live.get(&spot.name)) else {
                continue;
            };
            if text.paragraphs.iter().all(|p| p.source.is_none()) {
                continue;
            }
            let planned: Vec<&str> = text.paragraphs.iter().map(|p| p.text.trim_end()).collect();
            let typed: Vec<String> = now
                .trim_end_matches('\r')
                .split('\r')
                .map(|p| p.replace('\u{b}', " ").trim_end().to_string())
                .collect();
            if typed == planned {
                continue;
            }
            let mut values: Vec<(&Source, Vec<&str>)> = Vec::new();
            let mut add = |source, line| match values.iter_mut().find(|v| v.0 == source) {
                Some(v) => v.1.push(line),
                None => values.push((source, vec![line])),
            };
            if typed.len() == planned.len() {
                for (paragraph, line) in text.paragraphs.iter().zip(&typed) {
                    if let Some(source) = &paragraph.source {
                        add(source, line);
                    }
                }
            } else {
                // What the figure writes itself in front, such as a number, is not part of the first cell.
                let own = text
                    .paragraphs
                    .iter()
                    .zip(&typed)
                    .take_while(|(p, line)| p.source.is_none() && p.text.trim_end() == *line)
                    .count();
                let mut order: Vec<&Source> = text
                    .paragraphs
                    .iter()
                    .filter_map(|p| p.source.as_ref())
                    .collect();
                order.dedup();
                let lines = &typed[own..];
                for (i, line) in lines.iter().enumerate() {
                    add(order[i.min(order.len() - 1)], line);
                }
                for &source in order.iter().skip(lines.len()) {
                    add(source, "");
                }
            }
            for (source, lines) in values {
                // Empty lines are room between phrases, not phrases.
                let phrases = |lines: &[&str]| {
                    let lines = lines.iter().map(|l| l.trim());
                    lines
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let mut value = phrases(&lines);
                let old = match source {
                    Source::Cell(row, column) => self.cell(*row, *column),
                    Source::Words(id) => self.words(id),
                };
                let old = phrases(&old.split('\n').collect::<Vec<_>>());
                // A full column shows only the first phrases of a cell: the others stay.
                let shown = text
                    .paragraphs
                    .iter()
                    .filter(|p| p.source.as_ref() == Some(source))
                    .count();
                for phrase in old.split('\n').skip(shown) {
                    value = format!("{value}\n{phrase}").trim().to_string();
                }
                if value == old || taken.contains(source) {
                    continue;
                }
                taken.push(source.clone());
                match source {
                    Source::Cell(row, column) => {
                        let Some(row) = self.rows.get_mut(*row) else {
                            continue;
                        };
                        row.cells
                            .resize(row.cells.len().max(column + 1), String::new());
                        row.cells[*column] = value;
                    }
                    Source::Words(id) => {
                        self.words.insert(id.clone(), value);
                    }
                }
                changed = true;
            }
        }
        changed
    }
}

/// "•", "-", "12." and the like, as they stand in front of an item of a list.
pub(super) fn is_bullet(mark: &str) -> bool {
    let number = mark
        .strip_suffix(['.', ')'])
        .is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()));
    number || matches!(mark, "•" | "-" | "–" | "*" | "·" | "◦" | "▪")
}

/// Lines and tabs, with the quoted cells of Excel that hold line breaks and doubled quotes.
fn records(text: &str) -> Vec<Vec<String>> {
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{b}', "\n");
    let mut records = vec![vec![String::new()]];
    let mut chars = text.chars().peekable();
    let mut is_quoted = false;
    while let Some(c) = chars.next() {
        let Some(record) = records.last_mut() else {
            break;
        };
        let Some(cell) = record.last_mut() else { break };
        match c {
            '"' if is_quoted && chars.next_if_eq(&'"').is_some() => cell.push('"'),
            '"' if is_quoted => is_quoted = false,
            '"' if cell.is_empty() => is_quoted = true,
            '\t' if !is_quoted => record.push(String::new()),
            '\n' if !is_quoted => records.push(vec![String::new()]),
            c => cell.push(c),
        }
    }
    records
}
