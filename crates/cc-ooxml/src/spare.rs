//! A second copy of the labels (tags) of one slide. Impress drops every tag when it saves a deck, but keeps the
//! alternative text of ordinary shapes word for word, so the copy goes there, on a hidden shape.

use crate::cfb::{build_cfb_v3, read_cfb_streams, CfbNode, CFB_SIGNATURE};
use crate::persistence::{decode_payload_chunks, encode_payload_chunks, DEFAULT_TAG_CHUNK_SIZE};
use crate::xlsx::safe_read_zip_entries;
use crate::{base64_decode, base64_encode, OoxmlError, TAG_PAYLOAD_PREFIX};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// How the text of a copy starts.
pub const MARK: &str = "CCSPARE1:";
/// A chart slide takes about 10,000 characters. Much more is not ours.
const MOST_CHARS: usize = 8 << 20;
/// The stream of the data shape's container that holds all of it, zipped.
const PACKAGE: &str = "CCPackage";

pub type Tags = Vec<(String, String)>;

/// How a shape is found again. Impress keeps names, but renames titles and other placeholders, and numbers anew.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Place {
    Name(String),
    Placeholder(i32),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spare {
    /// When it was written, in milliseconds. The newest one speaks for the settings of the deck.
    pub at: u64,
    pub deck: Tags,
    pub slide: Tags,
    /// The tags of each labelled shape, with its turn (from 1) among the shapes of the same place.
    pub shapes: Vec<(Place, usize, Tags)>,
}

impl Spare {
    /// The copy as text: a zip of the tags, with the data of a chart slide as one more file, in base64.
    pub fn write(&self) -> Result<String, OoxmlError> {
        let mut copy = self.clone();
        let mut data = Vec::new();
        for (i, (.., tags)) in copy.shapes.iter_mut().enumerate() {
            // The data shape holds all of it twice; the zipped one is enough.
            if let Some(package) = package_in(tags) {
                tags.retain(|(key, _)| !key.starts_with(TAG_PAYLOAD_PREFIX));
                data.push((format!("data{i}"), package));
            }
        }
        data.push(("tags.json".into(), serde_json::to_vec(&copy).map_err(|e| OoxmlError::Json(e.to_string()))?));
        // The reader refuses what unpacks to far more than its size, which many like shapes can do.
        let mut zipped = zip_of(&data, CompressionMethod::Deflated)?;
        if safe_read_zip_entries(&zipped).is_err() {
            zipped = zip_of(&data, CompressionMethod::Stored)?;
            safe_read_zip_entries(&zipped)?;
        }
        Ok(format!("{MARK}{}", base64_encode(&zipped)))
    }

    /// `None` for any other text, and for a copy that is not whole.
    pub fn read(text: &str) -> Option<Self> {
        let body = text.strip_prefix(MARK).filter(|body| body.len() <= MOST_CHARS)?;
        let mut files = safe_read_zip_entries(&base64_decode(body).ok()?).ok()?;
        let mut copy: Self = serde_json::from_slice(files.get("tags.json")?).ok()?;
        for (i, (.., tags)) in copy.shapes.iter_mut().enumerate() {
            if let Some(package) = files.remove(&format!("data{i}")) {
                tags.extend(encode_payload_chunks(&container_of(package)?, DEFAULT_TAG_CHUNK_SIZE));
            }
        }
        // It comes from a file, which can be anybody's.
        for tags in [&mut copy.deck, &mut copy.slide].into_iter().chain(copy.shapes.iter_mut().map(|shape| &mut shape.2)) {
            tags.retain(|(key, _)| key.starts_with("CC_"));
        }
        Some(copy)
    }
}

fn package_in(tags: &[(String, String)]) -> Option<Vec<u8>> {
    let container = decode_payload_chunks(tags).ok()??;
    if !container.starts_with(&CFB_SIGNATURE) {
        return None;
    }
    read_cfb_streams(&container).ok()?.remove(PACKAGE)
}

/// The container as the plugin writes it: the files of the package, and the package itself.
fn container_of(package: Vec<u8>) -> Option<Vec<u8>> {
    let files = safe_read_zip_entries(&package).ok()?;
    let mut streams: Vec<CfbNode> = files.into_iter().map(|(name, bytes)| CfbNode::stream(&name, bytes)).collect();
    streams.push(CfbNode::stream(PACKAGE, package));
    build_cfb_v3(streams).ok()
}

fn zip_of(files: &[(String, Vec<u8>)], method: CompressionMethod) -> Result<Vec<u8>, OoxmlError> {
    let zip_error = |e: zip::result::ZipError| OoxmlError::Zip(e.to_string());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(name.as_str(), SimpleFileOptions::default().compression_method(method)).map_err(zip_error)?;
        zip.write_all(bytes).map_err(|e| OoxmlError::Zip(e.to_string()))?;
    }
    Ok(zip.finish().map_err(zip_error)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::tests::sample_package;
    use crate::persistence::{decode_payload_chunks, encode_payload_chunks, SlideContainerPackage, DEFAULT_TAG_CHUNK_SIZE};
    use crate::{base64_encode, TAG_PAYLOAD_PREFIX};
    use std::collections::BTreeMap;

    fn tags(list: &[(&str, &str)]) -> Tags {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// A chart slide: the data shape, a bar, and a title.
    fn chart_slide(container: &[u8]) -> Spare {
        let mut data = tags(&[("CC_CONTAINER_FORMAT", "cc_cfb_v3")]);
        data.extend(encode_payload_chunks(container, DEFAULT_TAG_CHUNK_SIZE));
        Spare {
            at: 42,
            deck: tags(&[("CC_PRES_SETTINGS", "{\"decimal_separator\":\",\"}")]),
            slide: tags(&[("CC_CHAPTER", "{\"name\":\"Zahlen \\\"Q4\\\" <ü>\",\"level\":0}")]),
            shapes: vec![
                (Place::Name("CC_SLIDE_CONTAINER".into()), 1, data),
                (Place::Name("Rectangle 3".into()), 2, tags(&[("CC_SHAPE_ID", "cc_bar_1"), ("CC_ELEMENT_ID", "el_1")])),
                (Place::Placeholder(1), 1, tags(&[("CC_FIELD", "{}")])),
            ],
        }
    }

    fn package() -> SlideContainerPackage {
        let mut pkg = sample_package();
        pkg.meta.links = (0..200).map(|i| format!("a link with some length, number {i}")).collect();
        pkg
    }

    fn payload(shape: &(Place, usize, Tags)) -> (Vec<u8>, BTreeMap<&str, &str>) {
        let rest = shape.2.iter().filter(|(k, _)| !k.starts_with(TAG_PAYLOAD_PREFIX)).map(|(k, v)| (k.as_str(), v.as_str())).collect();
        (decode_payload_chunks(&shape.2).unwrap().unwrap(), rest)
    }

    #[test]
    fn a_copy_comes_back_with_what_it_was_made_of_and_holds_the_chart_data_once() {
        let container = package().encode_cfb().unwrap();
        let spare = chart_slide(&container);
        let text = spare.write().unwrap();
        assert!(text.starts_with(MARK) && text[MARK.len()..].bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)), "nothing that XML would have to escape");
        assert!(text.len() < base64_encode(&container).len(), "{} characters for {} bytes", text.len(), container.len());

        let back = Spare::read(&text).unwrap();
        assert_eq!((back.at, &back.deck, &back.slide, &back.shapes[1..]), (spare.at, &spare.deck, &spare.slide, &spare.shapes[1..]));
        let ((data, rest), (_, was)) = (payload(&back.shapes[0]), payload(&spare.shapes[0]));
        assert_eq!(rest, was);
        assert!(data.starts_with(&crate::cfb::CFB_SIGNATURE), "as the plugin writes it");
        assert_eq!(SlideContainerPackage::decode_cfb(&data).unwrap(), package());
        assert_eq!(crate::cfb::read_cfb_streams(&data).unwrap(), crate::cfb::read_cfb_streams(&container).unwrap());
    }

    #[test]
    fn chart_data_that_cannot_be_read_is_kept_as_it_is() {
        let spare = chart_slide(b"not a container");
        assert_eq!(Spare::read(&spare.write().unwrap()).unwrap(), spare);
    }

    #[test]
    fn only_a_whole_copy_with_labels_of_ours_is_read() {
        let text = chart_slide(b"x").write().unwrap();
        for other in ["", "A chart of the sales", MARK, "CCSPARE1:!!!!", "CCSPARE1:UEsDBA==", &text[..text.len() / 2], &text.replacen(MARK, "CCSPARE2:", 1)] {
            assert_eq!(Spare::read(other), None, "{other:.40}");
        }
        let mut foreign = chart_slide(b"x");
        foreign.deck.push(("OTHER".into(), "1".into()));
        foreign.slide.push(("OTHER".into(), "1".into()));
        foreign.shapes[1].2.push(("OTHER".into(), "1".into()));
        assert_eq!(Spare::read(&foreign.write().unwrap()), Some(chart_slide(b"x")), "it comes from a file, which can be anybody's");
    }

    #[test]
    fn a_damaged_copy_never_crashes() {
        let text = chart_slide(&package().encode_cfb().unwrap()).write().unwrap();
        for at in (MARK.len()..text.len()).step_by(13) {
            let mut swapped = text.clone().into_bytes();
            swapped[at] = if swapped[at] == b'A' { b'B' } else { b'A' };
            let _ = Spare::read(&String::from_utf8(swapped).unwrap());
            let _ = Spare::read(&text[..at]);
        }
        // A package with a name that no container can hold.
        let package = zip_of(&[("x".repeat(60), Vec::new())], CompressionMethod::Stored).unwrap();
        let mut copy = chart_slide(b"x");
        copy.shapes[0].2.clear();
        let json = serde_json::to_vec(&copy).unwrap();
        let zipped = zip_of(&[("data0".into(), package), ("tags.json".into(), json)], CompressionMethod::Stored).unwrap();
        assert_eq!(Spare::read(&format!("{MARK}{}", base64_encode(&zipped))), None);
    }

    #[test]
    fn a_slide_of_thousands_of_like_shapes_is_still_read_back() {
        let shape = |i| (Place::Name("Oval".into()), i, tags(&[("CC_SHAPE_ROLE", &"point".repeat(40))]));
        let spare = Spare { shapes: (1..=3000).map(shape).collect(), ..Default::default() };
        assert_eq!(Spare::read(&spare.write().unwrap()), Some(spare));
    }
}
