pub mod cfb;
pub mod eml;
pub mod ods;
pub mod persistence;
pub mod reconcile;
pub mod spare;
pub mod xlsx;

use std::fmt;

pub const TAG_PRES_SETTINGS: &str = "CC_PRES_SETTINGS";
pub const SHAPE_STYLE_CONTAINER: &str = "CC_STYLE_CONTAINER";
pub const SHAPE_SLIDE_CONTAINER: &str = "CC_SLIDE_CONTAINER";
pub const TAG_SHAPE_ID: &str = "CC_SHAPE_ID";
pub const TAG_ELEMENT_ID: &str = "CC_ELEMENT_ID";
pub const TAG_SHAPE_ROLE: &str = "CC_SHAPE_ROLE";
pub const TAG_CONTAINER_FORMAT: &str = "CC_CONTAINER_FORMAT";
pub const TAG_PAYLOAD_CHUNKS: &str = "CC_PAYLOAD_CHUNKS";
pub const TAG_PAYLOAD_PREFIX: &str = "CC_PAYLOAD_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OoxmlError {
    Zip(String),
    Xml(String),
    Json(String),
    Cfb(String),
    SecurityGuard(String),
    InvalidFormat(String),
    /// Written by a newer version of ConsultingCraft.
    Newer,
}

impl fmt::Display for OoxmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zip(m) => write!(f, "ZIP error: {m}"),
            Self::Xml(m) => write!(f, "XML error: {m}"),
            Self::Json(m) => write!(f, "JSON error: {m}"),
            Self::Cfb(m) => write!(f, "CFB error: {m}"),
            Self::SecurityGuard(m) => write!(f, "Security guard triggered: {m}"),
            Self::InvalidFormat(m) => write!(f, "Invalid format: {m}"),
            Self::Newer => write!(f, "The charts on this slide were made with a newer version of ConsultingCraft. Update ConsultingCraft to edit them."),
        }
    }
}

impl std::error::Error for OoxmlError {}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, OoxmlError> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if clean.len() % 4 != 0 {
        return Err(OoxmlError::InvalidFormat("base64 length must be a multiple of 4".into()));
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks_exact(4) {
        let a = b64_val(chunk[0])
            .ok_or_else(|| OoxmlError::InvalidFormat("invalid base64 byte".into()))?;
        let b = b64_val(chunk[1])
            .ok_or_else(|| OoxmlError::InvalidFormat("invalid base64 byte".into()))?;
        let c = if chunk[2] == b'=' {
            None
        } else {
            Some(
                b64_val(chunk[2])
                    .ok_or_else(|| OoxmlError::InvalidFormat("invalid base64 byte".into()))?,
            )
        };
        let d = if chunk[3] == b'=' {
            None
        } else {
            Some(
                b64_val(chunk[3])
                    .ok_or_else(|| OoxmlError::InvalidFormat("invalid base64 byte".into()))?,
            )
        };
        if c.is_none() && d.is_some() {
            return Err(OoxmlError::InvalidFormat("invalid base64 padding".into()));
        }
        out.push((a << 2) | (b >> 4));
        if let Some(cv) = c {
            out.push(((b & 0x0F) << 4) | (cv >> 2));
            if let Some(dv) = d {
                out.push(((cv & 0x03) << 6) | dv);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        for sample in [
            &b""[..],
            &b"f"[..],
            &b"fo"[..],
            &b"foo"[..],
            &b"ConsultingCraft M2 persistence payload!"[..],
            &[0u8, 1, 2, 253, 254, 255],
        ] {
            let enc = base64_encode(sample);
            let dec = base64_decode(&enc).unwrap();
            assert_eq!(dec, sample);
        }
    }
}
