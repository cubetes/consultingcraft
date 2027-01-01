//! Clean-room pure-Rust `[MS-CFB]` v3 writer and reader (512-byte sectors, 64-byte mini-sectors).

use crate::OoxmlError;
use std::collections::BTreeMap;

const SECTOR_SIZE: usize = 512;
const MINI_SECTOR_SIZE: usize = 64;
const MINI_STREAM_CUTOFF: usize = 4096;
const DIR_ENTRY_SIZE: usize = 128;
const DIR_ENTRIES_PER_SECTOR: usize = SECTOR_SIZE / DIR_ENTRY_SIZE;
const U32S_PER_SECTOR: usize = SECTOR_SIZE / 4;

const FREESECT: u32 = 0xFFFF_FFFF;
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FATSECT: u32 = 0xFFFF_FFFD;
const NOSTREAM: u32 = 0xFFFF_FFFF;

const OBJ_UNKNOWN: u8 = 0;
const OBJ_STORAGE: u8 = 1;
const OBJ_STREAM: u8 = 2;
const OBJ_ROOT: u8 = 5;

const COLOR_RED: u8 = 0;
const COLOR_BLACK: u8 = 1;

pub const CFB_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Clone)]
enum NodeKind {
    Storage(Vec<CfbNode>),
    Stream(Vec<u8>),
}

#[derive(Clone)]
pub struct CfbNode {
    name: String,
    kind: NodeKind,
}

impl CfbNode {
    pub fn storage(name: impl Into<String>, children: Vec<CfbNode>) -> Self {
        Self {
            name: name.into(),
            kind: NodeKind::Storage(children),
        }
    }

    pub fn stream(name: impl Into<String>, data: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            kind: NodeKind::Stream(data),
        }
    }
}

struct FlatEntry {
    name: String,
    obj_type: u8,
    color: u8,
    left: u32,
    right: u32,
    child: u32,
    start_sector: u32,
    size: u64,
}

fn cfb_name_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let ua: Vec<u16> = a.encode_utf16().collect();
    let ub: Vec<u16> = b.encode_utf16().collect();
    ua.len().cmp(&ub.len()).then_with(|| {
        let up_a = a.chars().flat_map(|c| c.to_uppercase()).collect::<String>();
        let up_b = b.chars().flat_map(|c| c.to_uppercase()).collect::<String>();
        let uua: Vec<u16> = up_a.encode_utf16().collect();
        let uub: Vec<u16> = up_b.encode_utf16().collect();
        uua.cmp(&uub)
    })
}

fn assign_balanced_rbt(
    entries: &mut [FlatEntry],
    sorted_ids: &[u32],
    depth: usize,
    max_depth: usize,
) -> u32 {
    if sorted_ids.is_empty() {
        return NOSTREAM;
    }
    let mid = sorted_ids.len() / 2;
    let id = sorted_ids[mid];
    let left = assign_balanced_rbt(entries, &sorted_ids[..mid], depth + 1, max_depth);
    let right = assign_balanced_rbt(entries, &sorted_ids[mid + 1..], depth + 1, max_depth);
    entries[id as usize].left = left;
    entries[id as usize].right = right;
    entries[id as usize].color = if depth > 0 && depth == max_depth {
        COLOR_RED
    } else {
        COLOR_BLACK
    };
    id
}

fn tree_max_depth(len: usize) -> usize {
    if len <= 1 {
        0
    } else {
        (usize::BITS - 1 - len.leading_zeros()) as usize
    }
}

fn link_siblings(entries: &mut [FlatEntry], mut ids: Vec<u32>) -> u32 {
    if ids.is_empty() {
        return NOSTREAM;
    }
    ids.sort_by(|&a, &b| cfb_name_cmp(&entries[a as usize].name, &entries[b as usize].name));
    let max_depth = tree_max_depth(ids.len());
    assign_balanced_rbt(entries, &ids, 0, max_depth)
}

fn push_chain(fat: &mut Vec<u32>, start_sector: u32, count: usize) {
    for i in 0..count {
        let next = if i + 1 == count {
            ENDOFCHAIN
        } else {
            start_sector + i as u32 + 1
        };
        fat.push(next);
    }
}

fn write_dir_entry(buf: &mut [u8], entry: &FlatEntry) -> Result<(), OoxmlError> {
    buf.fill(0);
    if entry.obj_type == OBJ_UNKNOWN {
        buf[68..72].copy_from_slice(&NOSTREAM.to_le_bytes());
        buf[72..76].copy_from_slice(&NOSTREAM.to_le_bytes());
        buf[76..80].copy_from_slice(&NOSTREAM.to_le_bytes());
        return Ok(());
    }
    let utf16: Vec<u16> = entry.name.encode_utf16().collect();
    if utf16.len() >= 32 {
        return Err(OoxmlError::Cfb(format!(
            "CFB directory entry name exceeds 31 UTF-16 code units: {}",
            entry.name
        )));
    }
    for (i, unit) in utf16.iter().enumerate() {
        buf[i * 2..i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    let name_bytes_len = ((utf16.len() + 1) * 2) as u16;
    buf[64..66].copy_from_slice(&name_bytes_len.to_le_bytes());
    buf[66] = entry.obj_type;
    buf[67] = entry.color;
    buf[68..72].copy_from_slice(&entry.left.to_le_bytes());
    buf[72..76].copy_from_slice(&entry.right.to_le_bytes());
    buf[76..80].copy_from_slice(&entry.child.to_le_bytes());
    buf[116..120].copy_from_slice(&entry.start_sector.to_le_bytes());
    buf[120..128].copy_from_slice(&entry.size.to_le_bytes());
    Ok(())
}

pub fn build_cfb_v3(root_children: Vec<CfbNode>) -> Result<Vec<u8>, OoxmlError> {
    let mut entries = vec![FlatEntry {
        name: "Root Entry".to_string(),
        obj_type: OBJ_ROOT,
        color: COLOR_BLACK,
        left: NOSTREAM,
        right: NOSTREAM,
        child: NOSTREAM,
        start_sector: ENDOFCHAIN,
        size: 0,
    }];

    let mut mini_stream = Vec::<u8>::new();
    let mut mini_fat = Vec::<u32>::new();
    let mut large_streams: Vec<(usize, Vec<u8>)> = Vec::new();

    fn insert_children(
        parent_id: usize,
        children: Vec<CfbNode>,
        entries: &mut Vec<FlatEntry>,
        mini_stream: &mut Vec<u8>,
        mini_fat: &mut Vec<u32>,
        large_streams: &mut Vec<(usize, Vec<u8>)>,
    ) {
        let mut child_ids = Vec::with_capacity(children.len());
        for node in children {
            let id = entries.len();
            match node.kind {
                NodeKind::Storage(sub) => {
                    entries.push(FlatEntry {
                        name: node.name,
                        obj_type: OBJ_STORAGE,
                        color: COLOR_BLACK,
                        left: NOSTREAM,
                        right: NOSTREAM,
                        child: NOSTREAM,
                        start_sector: 0,
                        size: 0,
                    });
                    insert_children(id, sub, entries, mini_stream, mini_fat, large_streams);
                }
                NodeKind::Stream(data) => {
                    let size = data.len();
                    let start_sector = if size == 0 {
                        ENDOFCHAIN
                    } else if size < MINI_STREAM_CUTOFF {
                        let start_mini = mini_fat.len() as u32;
                        let n_mini = size.div_ceil(MINI_SECTOR_SIZE);
                        mini_stream.extend_from_slice(&data);
                        mini_stream.resize(mini_stream.len() + n_mini * MINI_SECTOR_SIZE - size, 0);
                        push_chain(mini_fat, start_mini, n_mini);
                        start_mini
                    } else {
                        large_streams.push((id, data));
                        0
                    };
                    entries.push(FlatEntry {
                        name: node.name,
                        obj_type: OBJ_STREAM,
                        color: COLOR_BLACK,
                        left: NOSTREAM,
                        right: NOSTREAM,
                        child: NOSTREAM,
                        start_sector,
                        size: size as u64,
                    });
                }
            }
            child_ids.push(id as u32);
        }
        entries[parent_id].child = link_siblings(entries, child_ids);
    }

    insert_children(
        0,
        root_children,
        &mut entries,
        &mut mini_stream,
        &mut mini_fat,
        &mut large_streams,
    );

    let mut body = Vec::<u8>::new();
    let mut fat = Vec::<u32>::new();

    if !mini_stream.is_empty() {
        let start = fat.len() as u32;
        let n_sec = mini_stream.len().div_ceil(SECTOR_SIZE);
        entries[0].start_sector = start;
        entries[0].size = mini_stream.len() as u64;
        body.extend_from_slice(&mini_stream);
        body.resize(body.len() + n_sec * SECTOR_SIZE - mini_stream.len(), 0);
        push_chain(&mut fat, start, n_sec);
    }

    let (minifat_start, num_minifat_sectors) = if !mini_fat.is_empty() {
        let start = fat.len() as u32;
        let n_sec = mini_fat.len().div_ceil(U32S_PER_SECTOR);
        let padded_entries = n_sec * U32S_PER_SECTOR;
        for &val in &mini_fat {
            body.extend_from_slice(&val.to_le_bytes());
        }
        for _ in mini_fat.len()..padded_entries {
            body.extend_from_slice(&FREESECT.to_le_bytes());
        }
        push_chain(&mut fat, start, n_sec);
        (start, n_sec as u32)
    } else {
        (ENDOFCHAIN, 0u32)
    };

    for (entry_id, data) in large_streams {
        let start = fat.len() as u32;
        let n_sec = data.len().div_ceil(SECTOR_SIZE);
        entries[entry_id].start_sector = start;
        body.extend_from_slice(&data);
        body.resize(body.len() + n_sec * SECTOR_SIZE - data.len(), 0);
        push_chain(&mut fat, start, n_sec);
    }

    let dir_start = fat.len() as u32;
    let dir_sectors = entries.len().div_ceil(DIR_ENTRIES_PER_SECTOR);
    let total_slots = dir_sectors * DIR_ENTRIES_PER_SECTOR;
    let mut dir_buf = vec![0u8; total_slots * DIR_ENTRY_SIZE];
    for slot in 0..total_slots {
        let offset = slot * DIR_ENTRY_SIZE;
        if let Some(entry) = entries.get(slot) {
            write_dir_entry(&mut dir_buf[offset..offset + DIR_ENTRY_SIZE], entry)?;
        } else {
            let empty = FlatEntry {
                name: String::new(),
                obj_type: OBJ_UNKNOWN,
                color: COLOR_RED,
                left: NOSTREAM,
                right: NOSTREAM,
                child: NOSTREAM,
                start_sector: 0,
                size: 0,
            };
            write_dir_entry(&mut dir_buf[offset..offset + DIR_ENTRY_SIZE], &empty)?;
        }
    }
    body.extend_from_slice(&dir_buf);
    push_chain(&mut fat, dir_start, dir_sectors);

    let mut num_fat_sectors = 1usize;
    while num_fat_sectors * U32S_PER_SECTOR < fat.len() + num_fat_sectors {
        num_fat_sectors += 1;
    }
    if num_fat_sectors > 109 {
        return Err(OoxmlError::Cfb(
            "CFB payload exceeds 109-sector header DIFAT limit".to_string(),
        ));
    }
    let fat_start = fat.len() as u32;
    for _ in 0..num_fat_sectors {
        fat.push(FATSECT);
    }
    let fat_total_entries = num_fat_sectors * U32S_PER_SECTOR;
    for &val in &fat {
        body.extend_from_slice(&val.to_le_bytes());
    }
    for _ in fat.len()..fat_total_entries {
        body.extend_from_slice(&FREESECT.to_le_bytes());
    }

    let mut header = [0u8; SECTOR_SIZE];
    header[0..8].copy_from_slice(&CFB_SIGNATURE);
    header[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
    header[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
    header[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    header[30..32].copy_from_slice(&9u16.to_le_bytes());
    header[32..34].copy_from_slice(&6u16.to_le_bytes());
    header[44..48].copy_from_slice(&(num_fat_sectors as u32).to_le_bytes());
    header[48..52].copy_from_slice(&dir_start.to_le_bytes());
    header[56..60].copy_from_slice(&(MINI_STREAM_CUTOFF as u32).to_le_bytes());
    header[60..64].copy_from_slice(&minifat_start.to_le_bytes());
    header[64..68].copy_from_slice(&num_minifat_sectors.to_le_bytes());
    header[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes());
    header[72..76].copy_from_slice(&0u32.to_le_bytes());
    for slot in 0..109usize {
        let val = if slot < num_fat_sectors {
            fat_start + slot as u32
        } else {
            FREESECT
        };
        let off = 76 + slot * 4;
        header[off..off + 4].copy_from_slice(&val.to_le_bytes());
    }

    let mut out = Vec::with_capacity(SECTOR_SIZE + body.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&body);
    Ok(out)
}

fn rd_u16(b: &[u8], off: usize) -> Result<u16, OoxmlError> {
    let slice = b
        .get(off..off + 2)
        .ok_or_else(|| OoxmlError::Cfb("unexpected EOF reading u16".into()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Result<u32, OoxmlError> {
    let slice = b
        .get(off..off + 4)
        .ok_or_else(|| OoxmlError::Cfb("unexpected EOF reading u32".into()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn rd_u64(b: &[u8], off: usize) -> Result<u64, OoxmlError> {
    let slice = b
        .get(off..off + 8)
        .ok_or_else(|| OoxmlError::Cfb("unexpected EOF reading u64".into()))?;
    let arr: [u8; 8] = slice
        .try_into()
        .map_err(|_| OoxmlError::Cfb("failed u64 slice".into()))?;
    Ok(u64::from_le_bytes(arr))
}

fn sector_slice(data: &[u8], sec: u32, sector_size: usize) -> Result<&[u8], OoxmlError> {
    let start = (sec as usize)
        .checked_add(1)
        .and_then(|s| s.checked_mul(sector_size))
        .ok_or_else(|| OoxmlError::Cfb("sector offset overflow".into()))?;
    let end = start
        .checked_add(sector_size)
        .ok_or_else(|| OoxmlError::Cfb("sector end overflow".into()))?;
    data.get(start..end)
        .ok_or_else(|| OoxmlError::Cfb(format!("sector {sec} out of bounds")))
}

fn read_chain(
    data: &[u8],
    fat: &[u32],
    start: u32,
    sector_size: usize,
    max_bytes: usize,
) -> Result<Vec<u8>, OoxmlError> {
    let mut out = Vec::new();
    let mut seen = vec![false; fat.len()];
    let mut cur = start;
    while cur != ENDOFCHAIN && cur != FREESECT {
        let idx = cur as usize;
        let next = *fat
            .get(idx)
            .ok_or_else(|| OoxmlError::Cfb(format!("FAT index {cur} out of bounds")))?;
        if std::mem::replace(&mut seen[idx], true) {
            return Err(OoxmlError::Cfb("FAT chain loop detected".into()));
        }
        if out.len().saturating_add(sector_size) > max_bytes.saturating_add(sector_size) {
            return Err(OoxmlError::Cfb("FAT chain exceeds maximum byte budget".into()));
        }
        out.extend_from_slice(sector_slice(data, cur, sector_size)?);
        cur = next;
    }
    Ok(out)
}

fn read_mini_chain(
    mini_stream: &[u8],
    mini_fat: &[u32],
    start: u32,
    size: usize,
) -> Result<Vec<u8>, OoxmlError> {
    let mut out = Vec::with_capacity(size.min(mini_stream.len()));
    let mut seen = vec![false; mini_fat.len()];
    let mut cur = start;
    while cur != ENDOFCHAIN && cur != FREESECT && out.len() < size {
        let idx = cur as usize;
        let next = *mini_fat
            .get(idx)
            .ok_or_else(|| OoxmlError::Cfb(format!("MiniFAT index {cur} out of bounds")))?;
        if std::mem::replace(&mut seen[idx], true) {
            return Err(OoxmlError::Cfb("MiniFAT chain loop detected".into()));
        }
        let off = idx
            .checked_mul(MINI_SECTOR_SIZE)
            .ok_or_else(|| OoxmlError::Cfb("mini-sector offset overflow".into()))?;
        let slice = mini_stream
            .get(off..off + MINI_SECTOR_SIZE)
            .ok_or_else(|| OoxmlError::Cfb(format!("mini-sector {cur} out of bounds")))?;
        let take = (size - out.len()).min(MINI_SECTOR_SIZE);
        out.extend_from_slice(&slice[..take]);
        cur = next;
    }
    if out.len() < size {
        return Err(OoxmlError::Cfb("mini-stream truncated".into()));
    }
    Ok(out)
}

/// Reads all streams from a `[MS-CFB]` v3 or v4 compound file into a flat map keyed by path
/// (e.g. `"model.json"` or `"storage/stream"`).
pub fn read_cfb_streams(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, OoxmlError> {
    if data.len() < SECTOR_SIZE || data[0..8] != CFB_SIGNATURE {
        return Err(OoxmlError::Cfb("invalid CFB signature".into()));
    }
    let major = rd_u16(data, 26)?;
    let sector_shift = rd_u16(data, 30)? as usize;
    let sector_size = 1usize
        .checked_shl(sector_shift as u32)
        .filter(|&s| s == 512 || s == 4096)
        .ok_or_else(|| OoxmlError::Cfb(format!("unsupported sector shift {sector_shift}")))?;
    if major != 3 && major != 4 {
        return Err(OoxmlError::Cfb(format!("unsupported CFB major version {major}")));
    }

    let num_fat = rd_u32(data, 44)? as usize;
    let dir_start = rd_u32(data, 48)?;
    let mini_cutoff = rd_u32(data, 56)? as usize;
    let minifat_start = rd_u32(data, 60)?;
    let u32s_per_sec = sector_size / 4;

    if num_fat > 109 {
        return Err(OoxmlError::Cfb("DIFAT chaining not supported".into()));
    }

    let mut seen_fat_secs = std::collections::HashSet::with_capacity(num_fat);
    let mut fat = Vec::with_capacity(num_fat * u32s_per_sec);
    for i in 0..num_fat {
        let sec = rd_u32(data, 76 + i * 4)?;
        if !seen_fat_secs.insert(sec) {
            return Err(OoxmlError::Cfb(format!("duplicate FAT sector {sec} in header DIFAT")));
        }
        let s = sector_slice(data, sec, sector_size)?;
        for j in 0..u32s_per_sec {
            fat.push(rd_u32(s, j * 4)?);
        }
    }

    let dir_bytes = read_chain(data, &fat, dir_start, sector_size, data.len())?;
    struct ParsedEntry {
        name: String,
        obj_type: u8,
        left: u32,
        right: u32,
        child: u32,
        start_sector: u32,
        size: u64,
    }

    let mut entries = Vec::new();
    for chunk in dir_bytes.chunks_exact(DIR_ENTRY_SIZE) {
        let name_len = rd_u16(chunk, 64)? as usize;
        let units = if name_len >= 2 && name_len <= 64 {
            (0..(name_len - 2) / 2)
                .map(|i| rd_u16(chunk, i * 2))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        // [MS-CFB] §2.6.1: v3 ignores the upper 32 bits of stream size.
        let size = if major == 3 {
            u64::from(rd_u32(chunk, 120)?)
        } else {
            rd_u64(chunk, 120)?
        };
        entries.push(ParsedEntry {
            name: String::from_utf16_lossy(&units),
            obj_type: chunk[66],
            left: rd_u32(chunk, 68)?,
            right: rd_u32(chunk, 72)?,
            child: rd_u32(chunk, 76)?,
            start_sector: rd_u32(chunk, 116)?,
            size,
        });
    }
    if entries.is_empty() || entries[0].obj_type != OBJ_ROOT {
        return Err(OoxmlError::Cfb("missing root directory entry".into()));
    }

    let mut mini_fat = Vec::new();
    if minifat_start != ENDOFCHAIN {
        let mf_bytes = read_chain(data, &fat, minifat_start, sector_size, data.len())?;
        for c in mf_bytes.chunks_exact(4) {
            mini_fat.push(u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        }
    }

    let root_start = entries[0].start_sector;
    let root_size = entries[0].size;
    let mini_stream = if root_start != ENDOFCHAIN {
        let mut ms = read_chain(data, &fat, root_start, sector_size, data.len())?;
        if (ms.len() as u64) > root_size {
            ms.truncate(root_size as usize);
        }
        ms
    } else {
        Vec::new()
    };

    let read_stream = |e: &ParsedEntry, path: &str| -> Result<Vec<u8>, OoxmlError> {
        if e.size > data.len() as u64 {
            return Err(OoxmlError::Cfb(format!("stream '{path}' size exceeds file length")));
        }
        let size = e.size as usize;
        if size == 0 || e.start_sector == ENDOFCHAIN {
            return Ok(Vec::new());
        }
        if size < mini_cutoff {
            return read_mini_chain(&mini_stream, &mini_fat, e.start_sector, size);
        }
        let mut raw = read_chain(data, &fat, e.start_sector, sector_size, size)?;
        if raw.len() < size {
            return Err(OoxmlError::Cfb(format!("stream '{path}' truncated")));
        }
        raw.truncate(size);
        Ok(raw)
    };

    let mut out = BTreeMap::new();
    // A file made to do harm can point back to an entry, or many times to the same bytes.
    let mut is_seen = vec![false; entries.len()];
    let mut total = 0;
    let mut todo = vec![(entries[0].child, String::new(), 0)];
    while let Some((id, prefix, depth)) = todo.pop() {
        if id == NOSTREAM {
            continue;
        }
        let e = entries.get(id as usize).ok_or_else(|| OoxmlError::Cfb("directory entry index out of bounds".into()))?;
        if std::mem::replace(&mut is_seen[id as usize], true) {
            return Err(OoxmlError::Cfb("directory loop detected".into()));
        }
        // Our own data has no folders at all.
        if depth > 32 {
            return Err(OoxmlError::Cfb("too many folders in folders".into()));
        }
        let path = if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) };
        match e.obj_type {
            OBJ_STREAM => {
                let bytes = read_stream(e, &path)?;
                total += bytes.len();
                if total > data.len() {
                    return Err(OoxmlError::Cfb("streams share their bytes".into()));
                }
                out.insert(path, bytes);
            }
            OBJ_STORAGE => todo.push((e.child, path, depth + 1)),
            _ => {}
        }
        todo.extend([(e.left, prefix.clone(), depth), (e.right, prefix, depth)]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cfb_round_trips_small_and_large_streams_and_storages() {
        let large: Vec<u8> = (0..9000).map(|i| (i * 37 % 251) as u8).collect();
        let bytes = build_cfb_v3(vec![
            CfbNode::stream("model.json", b"{\"ok\":true}".to_vec()),
            CfbNode::stream("datasheet.xlsx", large.clone()),
            CfbNode::storage(
                "nested",
                vec![CfbNode::stream("meta.json", b"{}".to_vec())],
            ),
        ])
        .unwrap();
        assert_eq!(&bytes[0..8], &CFB_SIGNATURE);
        let streams = read_cfb_streams(&bytes).unwrap();
        assert_eq!(streams.get("model.json").unwrap(), b"{\"ok\":true}");
        assert_eq!(streams.get("datasheet.xlsx").unwrap(), &large);
        assert_eq!(streams.get("nested/meta.json").unwrap(), b"{}");
    }

    #[test]
    fn a_folder_that_leads_back_to_itself_is_refused() {
        let mut bytes = build_cfb_v3(vec![CfbNode::stream("a", vec![1]), CfbNode::stream("b", vec![2])]).unwrap();
        let root = (rd_u32(&bytes, 48).unwrap() as usize + 1) * SECTOR_SIZE;
        for id in 0..2 {
            let entry = root + (id + 1) * DIR_ENTRY_SIZE;
            for (field, target) in [(68, 1 + id as u32), (72, 2 - id as u32)] {
                bytes[entry + field..entry + field + 4].copy_from_slice(&target.to_le_bytes());
            }
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(read_cfb_streams(&bytes)));
        assert!(receive.recv_timeout(std::time::Duration::from_secs(5)).expect("it goes round in circles").is_err());
    }

    #[test]
    fn folders_in_folders_without_an_end_are_refused() {
        let nested = |depth| (0..depth).fold(CfbNode::stream("a", vec![1]), |inner, _| CfbNode::storage("b", vec![inner]));
        assert_eq!(read_cfb_streams(&build_cfb_v3(vec![nested(5)]).unwrap()).unwrap().len(), 1);
        assert!(read_cfb_streams(&build_cfb_v3(vec![nested(100)]).unwrap()).is_err(), "a thousand times as deep takes a minute");
    }

    #[test]
    fn streams_that_claim_the_same_bytes_are_refused() {
        let small = ["b", "c", "d"].map(|name| CfbNode::stream(name, vec![2; 9]));
        let mut bytes = build_cfb_v3([CfbNode::stream("a", vec![1; 9_000])].into_iter().chain(small).collect()).unwrap();
        assert_eq!(read_cfb_streams(&bytes).unwrap().len(), 4);
        let first = (rd_u32(&bytes, 48).unwrap() as usize + 1) * SECTOR_SIZE + DIR_ENTRY_SIZE;
        let big = bytes[first + 116..first + 128].to_vec();
        for i in 1..4 {
            let entry = first + i * DIR_ENTRY_SIZE;
            bytes[entry + 116..entry + 128].copy_from_slice(&big);
        }
        assert!(read_cfb_streams(&bytes).is_err(), "a small file could fill the memory");
    }

    #[test]
    fn huge_mini_cutoff_and_stream_size_returns_err_without_oom() {
        let mut bytes = build_cfb_v3(vec![CfbNode::stream("a", vec![1, 2, 3])]).unwrap();
        bytes[56..60].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let first = (rd_u32(&bytes, 48).unwrap() as usize + 1) * SECTOR_SIZE + DIR_ENTRY_SIZE;
        bytes[first + 120..first + 124].copy_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
        assert!(read_cfb_streams(&bytes).is_err());
    }

    #[test]
    fn cfb_v4_fat_self_loop_returns_err_immediately() {
        let sector_size = 4096usize;
        let mut bytes = vec![0u8; sector_size * 2];
        bytes[0..8].copy_from_slice(&CFB_SIGNATURE);
        bytes[26..28].copy_from_slice(&4u16.to_le_bytes());
        bytes[30..32].copy_from_slice(&12u16.to_le_bytes());
        bytes[44..48].copy_from_slice(&1u32.to_le_bytes());
        bytes[48..52].copy_from_slice(&0u32.to_le_bytes());
        bytes[76..80].copy_from_slice(&0u32.to_le_bytes());
        // Sector 0 is both FAT[0] (pointing to itself) and dir_start.
        bytes[sector_size..sector_size + 4].copy_from_slice(&0u32.to_le_bytes());
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(read_cfb_streams(&bytes)));
        assert!(receive.recv_timeout(std::time::Duration::from_secs(5)).expect("FAT loop timed out").is_err());
    }

    #[test]
    fn cfb_v3_ignores_garbage_upper_32_bits_in_size() {
        let mut bytes = build_cfb_v3(vec![CfbNode::stream("a", b"hello".to_vec())]).unwrap();
        let first = (rd_u32(&bytes, 48).unwrap() as usize + 1) * SECTOR_SIZE + DIR_ENTRY_SIZE;
        bytes[first + 124..first + 128].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        let streams = read_cfb_streams(&bytes).unwrap();
        assert_eq!(streams.get("a").unwrap(), b"hello");
    }
}
