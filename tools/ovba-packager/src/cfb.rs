//! Clean-room `[MS-CFB]` v3 writer (512-byte sectors, 64-byte mini-sectors, 4096-byte cutoff).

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
        Self { name: name.into(), kind: NodeKind::Storage(children) }
    }

    pub fn stream(name: impl Into<String>, data: Vec<u8>) -> Self {
        Self { name: name.into(), kind: NodeKind::Stream(data) }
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

fn assign_balanced_rbt(entries: &mut [FlatEntry], sorted_ids: &[u32], depth: usize, max_depth: usize) -> u32 {
    if sorted_ids.is_empty() {
        return NOSTREAM;
    }
    let mid = sorted_ids.len() / 2;
    let id = sorted_ids[mid];
    let left = assign_balanced_rbt(entries, &sorted_ids[..mid], depth + 1, max_depth);
    let right = assign_balanced_rbt(entries, &sorted_ids[mid + 1..], depth + 1, max_depth);
    entries[id as usize].left = left;
    entries[id as usize].right = right;
    // Making only the deepest incomplete level RED preserves equal black-height on every path.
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

fn write_dir_entry(buf: &mut [u8], entry: &FlatEntry) {
    buf.fill(0);
    if entry.obj_type == OBJ_UNKNOWN {
        buf[68..72].copy_from_slice(&NOSTREAM.to_le_bytes());
        buf[72..76].copy_from_slice(&NOSTREAM.to_le_bytes());
        buf[76..80].copy_from_slice(&NOSTREAM.to_le_bytes());
        return;
    }
    let utf16: Vec<u16> = entry.name.encode_utf16().collect();
    assert!(utf16.len() < 32, "CFB directory entry name exceeds 31 UTF-16 code units: {}", entry.name);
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
}

pub fn build_cfb_v3(root_children: Vec<CfbNode>) -> Result<Vec<u8>, String> {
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

    // 1. MiniStream sectors stored in Root Entry.
    if !mini_stream.is_empty() {
        let start = fat.len() as u32;
        let n_sec = mini_stream.len().div_ceil(SECTOR_SIZE);
        entries[0].start_sector = start;
        entries[0].size = mini_stream.len() as u64;
        body.extend_from_slice(&mini_stream);
        body.resize(body.len() + n_sec * SECTOR_SIZE - mini_stream.len(), 0);
        push_chain(&mut fat, start, n_sec);
    }

    // 2. MiniFAT sectors.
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

    // 3. Large streams (>= 4096 bytes).
    for (entry_id, data) in large_streams {
        let start = fat.len() as u32;
        let n_sec = data.len().div_ceil(SECTOR_SIZE);
        entries[entry_id].start_sector = start;
        body.extend_from_slice(&data);
        body.resize(body.len() + n_sec * SECTOR_SIZE - data.len(), 0);
        push_chain(&mut fat, start, n_sec);
    }

    // 4. Directory sectors.
    let dir_start = fat.len() as u32;
    let dir_sectors = entries.len().div_ceil(DIR_ENTRIES_PER_SECTOR);
    let total_slots = dir_sectors * DIR_ENTRIES_PER_SECTOR;
    let mut dir_buf = vec![0u8; total_slots * DIR_ENTRY_SIZE];
    for slot in 0..total_slots {
        let offset = slot * DIR_ENTRY_SIZE;
        if let Some(entry) = entries.get(slot) {
            write_dir_entry(&mut dir_buf[offset..offset + DIR_ENTRY_SIZE], entry);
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
            write_dir_entry(&mut dir_buf[offset..offset + DIR_ENTRY_SIZE], &empty);
        }
    }
    body.extend_from_slice(&dir_buf);
    push_chain(&mut fat, dir_start, dir_sectors);

    // 5. FAT sectors.
    let mut num_fat_sectors = 1usize;
    while num_fat_sectors * U32S_PER_SECTOR < fat.len() + num_fat_sectors {
        num_fat_sectors += 1;
    }
    if num_fat_sectors > 109 {
        return Err("CFB payload exceeds 109-sector header DIFAT limit".to_string());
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

    // 6. Header sector (512 bytes).
    let mut header = [0u8; SECTOR_SIZE];
    header[0..8].copy_from_slice(&CFB_SIGNATURE);
    header[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
    header[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
    header[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    header[30..32].copy_from_slice(&9u16.to_le_bytes());
    header[32..34].copy_from_slice(&6u16.to_le_bytes());
    // NumDirSectors at 40..44 stays 0 for CFB v3.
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

#[cfg(test)]
pub mod reader {
    use super::*;

    struct ParsedEntry {
        name: String,
        obj_type: u8,
        color: u8,
        left: u32,
        right: u32,
        child: u32,
        start_sector: u32,
        size: u64,
    }

    pub struct CfbReader {
        data: Vec<u8>,
        fat: Vec<u32>,
        mini_fat: Vec<u32>,
        mini_stream: Vec<u8>,
        entries: Vec<ParsedEntry>,
    }

    fn rd_u16(b: &[u8], off: usize) -> u16 {
        u16::from_le_bytes([b[off], b[off + 1]])
    }

    fn rd_u32(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }

    fn rd_u64(b: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
    }

    fn sector_slice(data: &[u8], sec: u32) -> &[u8] {
        let start = (sec as usize + 1) * SECTOR_SIZE;
        &data[start..start + SECTOR_SIZE]
    }

    fn read_chain(data: &[u8], fat: &[u32], start: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cur = start;
        let mut guard = 0usize;
        while cur != ENDOFCHAIN && cur != FREESECT {
            out.extend_from_slice(sector_slice(data, cur));
            cur = fat[cur as usize];
            guard += 1;
            assert!(guard < 10_000, "FAT loop detected");
        }
        out
    }

    impl CfbReader {
        pub fn parse(data: &[u8]) -> Result<Self, String> {
            if data.len() < SECTOR_SIZE || data[0..8] != CFB_SIGNATURE {
                return Err("bad CFB header".to_string());
            }
            if rd_u16(data, 26) != 3 || rd_u32(data, 40) != 0 {
                return Err("expected CFB v3 with NumDirSectors=0".to_string());
            }
            let num_fat = rd_u32(data, 44) as usize;
            let dir_start = rd_u32(data, 48);
            let minifat_start = rd_u32(data, 60);

            let mut fat = Vec::with_capacity(num_fat * U32S_PER_SECTOR);
            for i in 0..num_fat {
                let sec = rd_u32(data, 76 + i * 4);
                let s = sector_slice(data, sec);
                for j in 0..U32S_PER_SECTOR {
                    fat.push(rd_u32(s, j * 4));
                }
            }

            let dir_bytes = read_chain(data, &fat, dir_start);
            let mut entries = Vec::new();
            for chunk in dir_bytes.chunks_exact(DIR_ENTRY_SIZE) {
                let name_len = rd_u16(chunk, 64) as usize;
                let units = if name_len >= 2 {
                    (0..(name_len - 2) / 2).map(|i| rd_u16(chunk, i * 2)).collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                entries.push(ParsedEntry {
                    name: String::from_utf16_lossy(&units),
                    obj_type: chunk[66],
                    color: chunk[67],
                    left: rd_u32(chunk, 68),
                    right: rd_u32(chunk, 72),
                    child: rd_u32(chunk, 76),
                    start_sector: rd_u32(chunk, 116),
                    size: rd_u64(chunk, 120),
                });
            }

            let mut mini_fat = Vec::new();
            if minifat_start != ENDOFCHAIN {
                let mf_bytes = read_chain(data, &fat, minifat_start);
                for c in mf_bytes.chunks_exact(4) {
                    mini_fat.push(rd_u32(c, 0));
                }
            }

            let root_start = entries[0].start_sector;
            let root_size = entries[0].size as usize;
            let mut mini_stream = if root_start != ENDOFCHAIN {
                read_chain(data, &fat, root_start)
            } else {
                Vec::new()
            };
            mini_stream.truncate(root_size);

            Ok(Self { data: data.to_vec(), fat, mini_fat, mini_stream, entries })
        }

        fn collect_children(&self, node: u32, out: &mut Vec<u32>, parent_red: bool) -> Result<usize, String> {
            if node == NOSTREAM {
                return Ok(1);
            }
            let e = &self.entries[node as usize];
            if parent_red && e.color == COLOR_RED {
                return Err(format!("RBT violation: consecutive RED node {}", e.name));
            }
            let bh_l = self.collect_children(e.left, out, e.color == COLOR_RED)?;
            out.push(node);
            let bh_r = self.collect_children(e.right, out, e.color == COLOR_RED)?;
            if bh_l != bh_r {
                return Err(format!("RBT black-height mismatch at {}", e.name));
            }
            Ok(bh_l + usize::from(e.color == COLOR_BLACK))
        }

        pub fn verify_rbt_and_read(&self, path: &[&str]) -> Result<Vec<u8>, String> {
            let mut cur_id = 0usize;
            for segment in path {
                let root = self.entries[cur_id].child;
                if root != NOSTREAM && self.entries[root as usize].color != COLOR_BLACK {
                    return Err("RBT root must be BLACK".to_string());
                }
                let mut kids = Vec::new();
                self.collect_children(root, &mut kids, false)?;
                let found = kids
                    .into_iter()
                    .find(|&id| self.entries[id as usize].name == *segment)
                    .ok_or_else(|| format!("stream/storage not found: {segment}"))?;
                cur_id = found as usize;
            }
            let e = &self.entries[cur_id];
            if e.obj_type != OBJ_STREAM {
                return Err(format!("{} is not a stream", e.name));
            }
            let size = e.size as usize;
            if size == 0 {
                return Ok(Vec::new());
            }
            let mut bytes = if size < MINI_STREAM_CUTOFF {
                let mut out = Vec::new();
                let mut sec = e.start_sector;
                while sec != ENDOFCHAIN && sec != FREESECT {
                    let off = sec as usize * MINI_SECTOR_SIZE;
                    out.extend_from_slice(&self.mini_stream[off..off + MINI_SECTOR_SIZE]);
                    sec = self.mini_fat[sec as usize];
                }
                out
            } else {
                read_chain(&self.data, &self.fat, e.start_sector)
            };
            bytes.truncate(size);
            Ok(bytes)
        }
    }
}
