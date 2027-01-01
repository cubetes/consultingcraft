//! ConsultingCraft 4-part clean-room slide-traveling persistence format.

use crate::cfb::{build_cfb_v3, read_cfb_streams, CfbNode, CFB_SIGNATURE};
use crate::xlsx::{read_xlsx, safe_read_zip_entries, write_xlsx, XlsxWorkbook};
use crate::{base64_decode, base64_encode, OoxmlError, TAG_PAYLOAD_CHUNKS, TAG_PAYLOAD_PREFIX};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const FORMAT_VERSION: u32 = 2;
pub const DEFAULT_TAG_CHUNK_SIZE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresentationSettings {
    pub format_version: u32,
    pub locale: String,
    pub decimal_separator: String,
    pub thousands_separator: String,
    pub date_format: String,
    pub percent_format: String,
    pub fiscal_year_start_month: u8,
    pub week_start_day: String,
    pub mru_colors: Vec<u32>,
    pub active_theme_id: String,
    pub case_code: String,
    pub case_name: String,
}

impl Default for PresentationSettings {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            locale: "en-US".into(),
            decimal_separator: ".".into(),
            thousands_separator: ",".into(),
            date_format: "yyyy-mm-dd".into(),
            percent_format: "0.0%".into(),
            fiscal_year_start_month: 1,
            week_start_day: "monday".into(),
            mru_colors: vec![0x1B365D, 0x00A896, 0xD97706, 0x2E75B6],
            active_theme_id: "consulting-navy".into(),
            case_code: String::new(),
            case_name: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleContainer {
    pub format_version: u32,
    pub theme_id: String,
    pub brand_name: String,
    pub palette_rgbs: Vec<u32>,
    pub font_family: String,
    pub style_xml: String,
}

impl Default for StyleContainer {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            theme_id: "consulting-navy".into(),
            brand_name: "ConsultingCraft Default".into(),
            palette_rgbs: vec![0x1B365D, 0x00A896, 0xD97706, 0x2E75B6, 0xDC2626, 0x15803D],
            font_family: "Calibri".into(),
            style_xml: "<ccStyle version=\"1\" theme=\"consulting-navy\"/>".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlideContainerMeta {
    pub format_version: u32,
    pub locale: String,
    pub orientation: String,
    pub decimal_separator: String,
    pub links: Vec<String>,
    pub updated_at_ms: u64,
}

impl Default for SlideContainerMeta {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            locale: "en-US".into(),
            orientation: "landscape".into(),
            decimal_separator: ".".into(),
            links: Vec::new(),
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct RectPtBaseline {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualOverrides {
    pub text_overridden: bool,
    pub fill_overridden: bool,
    pub position_overridden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeBaseline {
    pub cc_shape_id: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgb: Option<u32>,
    pub bounds_pt: RectPtBaseline,
    #[serde(default)]
    pub manual_overrides: ManualOverrides,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackedObject {
    pub element_id: String,
    pub kind: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_config: Option<serde_json::Value>,
    pub linked_shapes: Vec<ShapeBaseline>,
    /// PowerPoint's own numbers of all its shapes when it was drawn last. A copy has the same labels and other numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shape_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideModel {
    pub format_version: u32,
    pub container_id: String,
    pub objects: Vec<TrackedObject>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlideContainerPackage {
    pub model: SlideModel,
    pub datasheet: XlsxWorkbook,
    pub meta: SlideContainerMeta,
}

/// Looks at the version alone: the rest may have another form in a newer one, and writing it back would lose data.
pub fn check_version(raw: &[u8]) -> Result<(), OoxmlError> {
    #[derive(Deserialize)]
    struct Version {
        #[serde(default)]
        format_version: u32,
    }
    let version: Version = serde_json::from_slice(raw).map_err(|e| OoxmlError::Json(e.to_string()))?;
    if version.format_version > FORMAT_VERSION { Err(OoxmlError::Newer) } else { Ok(()) }
}

fn read_model(raw: &[u8]) -> Result<SlideModel, OoxmlError> {
    check_version(raw)?;
    let model: SlideModel = serde_json::from_slice(raw).map_err(|e| OoxmlError::Json(e.to_string()))?;
    // It is written again by this version, with what is new in it.
    Ok(SlideModel { format_version: FORMAT_VERSION, ..model })
}

/// Reads the sheets again at once: with one that is refused later, every chart of the slide would be lost.
pub fn write_sheets(book: &XlsxWorkbook) -> Result<Vec<u8>, OoxmlError> {
    let bytes = write_xlsx(book)?;
    read_xlsx(&bytes)?;
    Ok(bytes)
}

impl SlideContainerPackage {
    fn encode_zip_with_xlsx(model_json: &[u8], meta_json: &[u8], xlsx_bytes: &[u8]) -> Result<Vec<u8>, OoxmlError> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut out);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zip.start_file("model.json", opts)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.write_all(model_json)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.start_file("datasheet.xlsx", opts)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.write_all(xlsx_bytes)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.start_file("meta.json", opts)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.write_all(meta_json)
                .map_err(|e| OoxmlError::Zip(e.to_string()))?;
            zip.finish().map_err(|e| OoxmlError::Zip(e.to_string()))?;
        }
        Ok(out.into_inner())
    }

    pub fn encode_zip(&self) -> Result<Vec<u8>, OoxmlError> {
        let model_json =
            serde_json::to_vec(&self.model).map_err(|e| OoxmlError::Json(e.to_string()))?;
        let meta_json =
            serde_json::to_vec(&self.meta).map_err(|e| OoxmlError::Json(e.to_string()))?;
        let xlsx_bytes = write_sheets(&self.datasheet)?;
        Self::encode_zip_with_xlsx(&model_json, &meta_json, &xlsx_bytes)
    }

    pub fn decode_zip(bytes: &[u8]) -> Result<Self, OoxmlError> {
        let entries = safe_read_zip_entries(bytes)?;
        let model_raw = entries
            .get("model.json")
            .ok_or_else(|| OoxmlError::InvalidFormat("container ZIP missing model.json".into()))?;
        let xlsx_raw = entries.get("datasheet.xlsx").ok_or_else(|| {
            OoxmlError::InvalidFormat("container ZIP missing datasheet.xlsx".into())
        })?;
        let meta_raw = entries
            .get("meta.json")
            .ok_or_else(|| OoxmlError::InvalidFormat("container ZIP missing meta.json".into()))?;

        let model = read_model(model_raw)?;
        let datasheet = read_xlsx(xlsx_raw)?;
        let meta: SlideContainerMeta =
            serde_json::from_slice(meta_raw).map_err(|e| OoxmlError::Json(e.to_string()))?;
        Ok(Self {
            model,
            datasheet,
            meta,
        })
    }

    /// Encodes the slide container inside a clean-room `[MS-CFB]` v3 compound file containing
    /// `model.json`, `datasheet.xlsx`, `meta.json`, and `CCPackage` (ZIP bundle).
    pub fn encode_cfb(&self) -> Result<Vec<u8>, OoxmlError> {
        let model_json =
            serde_json::to_vec(&self.model).map_err(|e| OoxmlError::Json(e.to_string()))?;
        let meta_json =
            serde_json::to_vec(&self.meta).map_err(|e| OoxmlError::Json(e.to_string()))?;
        let xlsx_bytes = write_sheets(&self.datasheet)?;
        let zip_bytes = Self::encode_zip_with_xlsx(&model_json, &meta_json, &xlsx_bytes)?;
        build_cfb_v3(vec![
            CfbNode::stream("model.json", model_json),
            CfbNode::stream("datasheet.xlsx", xlsx_bytes),
            CfbNode::stream("meta.json", meta_json),
            CfbNode::stream("CCPackage", zip_bytes),
        ])
    }

    pub fn decode_cfb(bytes: &[u8]) -> Result<Self, OoxmlError> {
        let streams = read_cfb_streams(bytes)?;
        if let (Some(model_raw), Some(xlsx_raw), Some(meta_raw)) = (
            streams.get("model.json"),
            streams.get("datasheet.xlsx"),
            streams.get("meta.json"),
        ) {
            let model = read_model(model_raw)?;
            let datasheet = read_xlsx(xlsx_raw)?;
            let meta: SlideContainerMeta =
                serde_json::from_slice(meta_raw).map_err(|e| OoxmlError::Json(e.to_string()))?;
            return Ok(Self {
                model,
                datasheet,
                meta,
            });
        }
        if let Some(pkg_zip) = streams.get("CCPackage") {
            return Self::decode_zip(pkg_zip);
        }
        Err(OoxmlError::InvalidFormat(
            "CFB container missing model.json/datasheet.xlsx/meta.json and CCPackage".into(),
        ))
    }

    pub fn decode_auto(bytes: &[u8]) -> Result<Self, OoxmlError> {
        if bytes.len() >= 8 && bytes[0..8] == CFB_SIGNATURE {
            Self::decode_cfb(bytes)
        } else if bytes.len() >= 4 && bytes[0..4] == [0x50, 0x4B, 0x03, 0x04] {
            Self::decode_zip(bytes)
        } else {
            Err(OoxmlError::InvalidFormat(
                "unrecognized slide container magic bytes (expected CFB or ZIP)".into(),
            ))
        }
    }
}

pub fn encode_payload_chunks(blob: &[u8], chunk_size: usize) -> Vec<(String, String)> {
    let b64 = base64_encode(blob);
    let step = chunk_size.max(64);
    let mut tags = Vec::new();
    let mut count = 0usize;
    let bytes = b64.as_bytes();
    for chunk in bytes.chunks(step) {
        let val = std::str::from_utf8(chunk).unwrap_or_default().to_string();
        tags.push((format!("{TAG_PAYLOAD_PREFIX}{count}"), val));
        count += 1;
    }
    tags.insert(0, (TAG_PAYLOAD_CHUNKS.to_string(), count.to_string()));
    tags
}

pub fn decode_payload_chunks(tags: &[(String, String)]) -> Result<Option<Vec<u8>>, OoxmlError> {
    let map: BTreeMap<&str, &str> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let Some(count_str) = map.get(TAG_PAYLOAD_CHUNKS) else {
        return Ok(None);
    };
    let count: usize = count_str
        .parse()
        .map_err(|_| OoxmlError::InvalidFormat("invalid CC_PAYLOAD_CHUNKS count".into()))?;
    let mut joined = String::new();
    for i in 0..count {
        let key = format!("{TAG_PAYLOAD_PREFIX}{i}");
        let part = map
            .get(key.as_str())
            .ok_or_else(|| OoxmlError::InvalidFormat(format!("missing payload chunk {key}")))?;
        joined.push_str(part);
    }
    Ok(Some(base64_decode(&joined)?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::xlsx::{XlsxCell, XlsxSheet, XlsxValue};

    #[test]
    fn settings_of_a_deck_from_before_the_case_fields_are_still_read() {
        let mut json = serde_json::to_value(PresentationSettings::default()).unwrap();
        json.as_object_mut().unwrap().retain(|key, _| !key.starts_with("case_"));
        json["decimal_separator"] = ",".into();
        let settings: PresentationSettings = serde_json::from_value(json).expect("fields may be missing");
        assert_eq!((settings.decimal_separator.as_str(), settings.case_code.as_str()), (",", ""));
    }

    pub(crate) fn sample_package() -> SlideContainerPackage {
        let mut sheet = XlsxSheet::new("Sheet1");
        sheet.set(0, 0, XlsxCell::string("Region"));
        sheet.set(0, 1, XlsxCell::string("Rev"));
        sheet.set(1, 0, XlsxCell::string("EMEA"));
        sheet.set(1, 1, XlsxCell::number(33.33));
        sheet.set(2, 0, XlsxCell::string("AMER"));
        sheet.set(2, 1, XlsxCell::number(33.33));
        sheet.set(3, 0, XlsxCell::string("APAC"));
        sheet.set(3, 1, XlsxCell::number(33.34));
        sheet.set(4, 0, XlsxCell::string("Total"));
        sheet.set(4, 1, XlsxCell::formula("=SUM(B2:B4)", XlsxValue::Number(100.0)));

        SlideContainerPackage {
            model: SlideModel {
                format_version: FORMAT_VERSION,
                container_id: "el_demo_1".into(),
                objects: vec![TrackedObject {
                    element_id: "el_demo_1".into(),
                    kind: "data_container".into(),
                    title: "Regional Revenue".into(),
                    sheet_name: None,
                    chart_config: None,
                    shape_ids: Vec::new(),
                    linked_shapes: vec![
                        ShapeBaseline {
                            cc_shape_id: "cc_card_1".into(),
                            role: "container_card".into(),
                            text: Some("ConsultingCraft Data Container".into()),
                            fill_rgb: Some(0xF8FAFC),
                            bounds_pt: RectPtBaseline {
                                left: 120.0,
                                top: 120.0,
                                width: 320.0,
                                height: 180.0,
                            },
                            manual_overrides: ManualOverrides::default(),
                        },
                        ShapeBaseline {
                            cc_shape_id: "cc_label_1".into(),
                            role: "summary_label".into(),
                            text: Some("Total: 100".into()),
                            fill_rgb: Some(0xEEF2F6),
                            bounds_pt: RectPtBaseline {
                                left: 120.0,
                                top: 316.0,
                                width: 320.0,
                                height: 44.0,
                            },
                            manual_overrides: ManualOverrides::default(),
                        },
                    ],
                }],
            },
            datasheet: XlsxWorkbook::single_sheet(sheet),
            meta: SlideContainerMeta::default(),
        }
    }

    #[test]
    fn one_cell_far_away_does_not_lock_the_slide() {
        let mut pkg = sample_package();
        pkg.datasheet.sheets[0].set(499, 499, crate::xlsx::XlsxCell::number(1.0));
        assert_eq!(SlideContainerPackage::decode_auto(&pkg.encode_cfb().unwrap()).unwrap().datasheet.sheets[0].dimensions(), (500, 500));
        pkg.datasheet.sheets[0].set(1_048_575, 16_383, crate::xlsx::XlsxCell::number(1.0));
        // Not refused: the other charts of the slide must stay open.
        assert_eq!(SlideContainerPackage::decode_auto(&pkg.encode_cfb().unwrap()).unwrap(), pkg);
    }

    #[test]
    fn what_could_not_be_read_again_is_not_written() {
        let mut pkg = sample_package();
        for row in 0..5_000 {
            for col in 0..50 {
                pkg.datasheet.sheets[0].set(row, col, crate::xlsx::XlsxCell::string(format!("Region {row} of {col}")));
            }
        }
        assert!(pkg.encode_cfb().is_err(), "the charts of the slide would be lost");
    }

    #[test]
    fn settings_of_a_newer_version_are_noticed() {
        assert!(check_version(br#"{"format_version": 1, "case_name": "Alpha"}"#).is_ok());
        assert!(check_version(br#"{"case_name": "Alpha"}"#).is_ok(), "fields may be missing");
        let newer = format!(r#"{{"format_version": {}, "case_name": ["Alpha"]}}"#, FORMAT_VERSION + 1);
        assert!(matches!(check_version(newer.as_bytes()), Err(OoxmlError::Newer)));
    }

    #[test]
    fn a_slide_of_an_older_version_is_written_with_the_number_of_this_one() {
        let mut old = sample_package();
        old.model.format_version = 1;
        let read = SlideContainerPackage::decode_cfb(&old.encode_cfb().unwrap()).unwrap();
        assert_eq!(read.model.format_version, FORMAT_VERSION, "or an older plugin would drop what is new in it");
    }

    /// The same damage in every run. It only has to end well: an error is fine, a panic is not.
    #[test]
    fn damaged_data_is_an_error_and_never_a_crash() {
        let mut seed = 7u64;
        let mut random = move |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        let mut damage = |bytes: &mut Vec<u8>| {
            const ODD: [&[u8]; 8] = [b"", b"<", b"\"", b"&", b"-1", b"99999999999999999999", "é".as_bytes(), b"\xff"];
            for _ in 0..1 + random(3) {
                let at = random(bytes.len());
                let end = (at + random(4)).min(bytes.len());
                bytes.splice(at..end, ODD[random(ODD.len())].iter().copied());
            }
        };
        let mut pkg = sample_package();
        pkg.datasheet.sheets[0].cells.get_mut(&(0, 0)).unwrap().fill_rgb = Some(0x1B365D);
        let whole = pkg.encode_cfb().unwrap();
        let sheets = crate::xlsx::safe_read_zip_entries(&write_xlsx(&pkg.datasheet).unwrap()).unwrap();
        for _ in 0..1_500 {
            let mut bytes = whole.clone();
            damage(&mut bytes);
            let _ = SlideContainerPackage::decode_auto(&bytes);

            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            for (name, part) in &sheets {
                let mut part = part.clone();
                damage(&mut part);
                zip.start_file(name.as_str(), SimpleFileOptions::default()).unwrap();
                zip.write_all(&part).unwrap();
            }
            let _ = crate::xlsx::read_xlsx(&zip.finish().unwrap().into_inner());
        }
    }

    #[test]
    fn data_of_a_newer_version_is_refused_and_a_kind_of_object_we_do_not_know_is_kept() {
        let mut pkg = sample_package();
        let unknown = serde_json::json!({"kind": "hologram", "depth": 3});
        pkg.model.objects.push(TrackedObject {
            element_id: "cc_new_1".into(),
            kind: "hologram_chart".into(),
            title: String::new(),
            sheet_name: None,
            chart_config: Some(unknown.clone()),
            linked_shapes: Vec::new(),
            shape_ids: Vec::new(),
        });
        let read = SlideContainerPackage::decode_auto(&pkg.encode_cfb().unwrap()).unwrap();
        assert_eq!(read.model.objects.last().unwrap().chart_config, Some(unknown));

        pkg.model.format_version = FORMAT_VERSION + 1;
        for bytes in [pkg.encode_cfb().unwrap(), pkg.encode_zip().unwrap()] {
            assert_eq!(SlideContainerPackage::decode_auto(&bytes), Err(OoxmlError::Newer));
        }
        let newer = format!(r#"{{"format_version": {}, "layers": []}}"#, FORMAT_VERSION + 1);
        assert_eq!(read_model(newer.as_bytes()), Err(OoxmlError::Newer), "in a form of its own");
    }

    #[test]
    fn golden_slide_container_zip_and_cfb_and_chunks_round_trip() {
        let pkg = sample_package();

        let zip_bytes = pkg.encode_zip().unwrap();
        assert_eq!(SlideContainerPackage::decode_zip(&zip_bytes).unwrap(), pkg);
        assert_eq!(SlideContainerPackage::decode_auto(&zip_bytes).unwrap(), pkg);

        let cfb_bytes = pkg.encode_cfb().unwrap();
        assert_eq!(&cfb_bytes[0..8], &CFB_SIGNATURE);
        assert_eq!(SlideContainerPackage::decode_cfb(&cfb_bytes).unwrap(), pkg);
        assert_eq!(SlideContainerPackage::decode_auto(&cfb_bytes).unwrap(), pkg);

        let tags = encode_payload_chunks(&cfb_bytes, 512);
        let decoded = decode_payload_chunks(&tags).unwrap().unwrap();
        assert_eq!(decoded, cfb_bytes);
        assert_eq!(SlideContainerPackage::decode_auto(&decoded).unwrap(), pkg);
    }
}
