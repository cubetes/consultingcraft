//! Clean-room `[MS-OVBA]` Section 2.4.1 compression and decompression.

const CHUNK_MAX_DECOMPRESSED: usize = 4096;
const CONTAINER_SIGNATURE: u8 = 0x01;
const CHUNK_SIGNATURE_BITS: u16 = 0b011 << 12;

fn copy_token_params(decompressed_offset: usize) -> (u32, u16, u16) {
    let mut bit_count = 4u32;
    while (1usize << bit_count) < decompressed_offset {
        bit_count += 1;
    }
    let length_mask = 0xFFFFu16 >> bit_count;
    let offset_mask = !length_mask;
    (bit_count, length_mask, offset_mask)
}

fn find_best_match(chunk: &[u8], pos: usize, max_offset: usize, max_len: usize) -> Option<(usize, usize)> {
    let start_bound = pos.saturating_sub(max_offset);
    let mut best_len = 0usize;
    let mut best_offset = 0usize;
    for candidate in start_bound..pos {
        let mut m = 0usize;
        while m < max_len && chunk[candidate + m] == chunk[pos + m] {
            m += 1;
        }
        if m >= 3 && m > best_len {
            best_len = m;
            best_offset = pos - candidate;
            if best_len == max_len {
                break;
            }
        }
    }
    if best_len >= 3 {
        Some((best_offset, best_len))
    } else {
        None
    }
}

pub fn compress_ovba(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    out.push(CONTAINER_SIGNATURE);
    if data.is_empty() {
        return out;
    }

    for chunk in data.chunks(CHUNK_MAX_DECOMPRESSED) {
        let mut payload = Vec::with_capacity(chunk.len());
        let mut d = 0usize;
        while d < chunk.len() {
            let flag_idx = payload.len();
            payload.push(0);
            let mut flags = 0u8;
            for bit in 0..8 {
                if d >= chunk.len() {
                    break;
                }
                let matched = if d > 0 {
                    let (bit_count, length_mask, _) = copy_token_params(d);
                    let max_len = (length_mask as usize + 3).min(chunk.len() - d);
                    let max_offset = 1usize << bit_count;
                    find_best_match(chunk, d, max_offset, max_len)
                        .map(|(off, len)| (bit_count, off, len))
                } else {
                    None
                };
                if let Some((bit_count, off, len)) = matched {
                    let length_bits = 16 - bit_count;
                    let token = (((off - 1) as u16) << length_bits) | ((len - 3) as u16);
                    payload.extend_from_slice(&token.to_le_bytes());
                    flags |= 1 << bit;
                    d += len;
                } else {
                    payload.push(chunk[d]);
                    d += 1;
                }
            }
            payload[flag_idx] = flags;
        }

        if payload.len() > CHUNK_MAX_DECOMPRESSED
            || (chunk.len() == CHUNK_MAX_DECOMPRESSED && payload.len() >= CHUNK_MAX_DECOMPRESSED)
        {
            // Raw uncompressed chunk: compressed_chunk_size = chunk.len() - 1, sig = 0b011, flag = 0.
            // For a full 4096-byte chunk this is 0x3FFF; partial chunks preserve exact length on round-trip.
            let header = ((chunk.len() - 1) as u16) | CHUNK_SIGNATURE_BITS;
            out.extend_from_slice(&header.to_le_bytes());
            out.extend_from_slice(chunk);
        } else {
            let header = ((payload.len() + 2 - 3) as u16) | CHUNK_SIGNATURE_BITS | 0x8000;
            out.extend_from_slice(&header.to_le_bytes());
            out.extend_from_slice(&payload);
        }
    }

    out
}

pub fn decompress_ovba(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.is_empty() || data[0] != CONTAINER_SIGNATURE {
        return Err("invalid MS-OVBA signature byte".to_string());
    }
    let mut out = Vec::new();
    let mut pos = 1usize;

    while pos < data.len() {
        if pos + 2 > data.len() {
            return Err("truncated MS-OVBA chunk header".to_string());
        }
        let header = u16::from_le_bytes([data[pos], data[pos + 1]]);
        pos += 2;

        let sig = (header >> 12) & 0b111;
        if sig != 0b011 {
            return Err(format!("invalid MS-OVBA chunk signature: {sig:#b}"));
        }
        let chunk_data_len = (header & 0x0FFF) as usize + 1;
        let is_compressed = (header & 0x8000) != 0;

        if pos + chunk_data_len > data.len() {
            return Err("truncated MS-OVBA chunk body".to_string());
        }
        let chunk_end = pos + chunk_data_len;

        if !is_compressed {
            out.extend_from_slice(&data[pos..chunk_end]);
            pos = chunk_end;
            continue;
        }

        let chunk_out_start = out.len();
        while pos < chunk_end {
            let flags = data[pos];
            pos += 1;
            for bit in 0..8 {
                if pos >= chunk_end {
                    break;
                }
                if (flags & (1 << bit)) == 0 {
                    out.push(data[pos]);
                    pos += 1;
                } else {
                    if pos + 2 > chunk_end {
                        return Err("truncated MS-OVBA CopyToken".to_string());
                    }
                    let token = u16::from_le_bytes([data[pos], data[pos + 1]]);
                    pos += 2;
                    let diff = out.len() - chunk_out_start;
                    if diff == 0 {
                        return Err("invalid CopyToken at chunk offset 0".to_string());
                    }
                    let (bit_count, length_mask, offset_mask) = copy_token_params(diff);
                    let length = (token & length_mask) as usize + 3;
                    let offset = ((token & offset_mask) >> (16 - bit_count)) as usize + 1;
                    if offset > diff {
                        return Err(format!("CopyToken offset {offset} exceeds chunk offset {diff}"));
                    }
                    for _ in 0..length {
                        let byte = out[out.len() - offset];
                        out.push(byte);
                    }
                }
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incompressible_partial_final_chunk_round_trips() {
        let mut state = 0x9E37_79B9u32;
        let mut buf = Vec::with_capacity(3900);
        for _ in 0..3900 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            buf.push((state >> 24) as u8);
        }
        let compressed = compress_ovba(&buf);
        let decompressed = decompress_ovba(&compressed).unwrap();
        assert_eq!(decompressed, buf);
    }
}
