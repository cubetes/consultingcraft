use serde::{Deserialize, Serialize};

/// Normalized or pixel-space OCR text box from Vision / Tesseract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrTextBox {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_conf")]
    pub confidence: f64,
}

fn default_conf() -> f64 {
    1.0
}

impl OcrTextBox {
    pub fn cx(&self) -> f64 {
        self.x + self.width * 0.5
    }
    pub fn cy(&self) -> f64 {
        self.y + self.height * 0.5
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

/// Detected chart bar/column rectangle primitive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub series_hint: Option<String>,
}

impl DetectedRect {
    pub fn cx(&self) -> f64 {
        self.x + self.width * 0.5
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReconstructedSeries {
    pub name: String,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReconstructedChart {
    pub chart_type: String,
    pub title: String,
    pub categories: Vec<String>,
    pub series: Vec<ReconstructedSeries>,
    pub csv: String,
}

/// Maps common Cyrillic/Greek OCR lookalike characters to ASCII Latin equivalents.
pub fn normalize_ocr_text(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            'А' | 'Α' => 'A',
            'В' | 'Β' => 'B',
            'С' => 'C',
            'Е' | 'Ε' => 'E',
            'Н' | 'Η' => 'H',
            'К' | 'Κ' => 'K',
            'М' | 'Μ' => 'M',
            'О' | 'Ο' => 'O',
            'Р' | 'Ρ' => 'P',
            'Т' | 'Τ' => 'T',
            'Х' | 'Χ' => 'X',
            'а' => 'a',
            'с' => 'c',
            'е' => 'e',
            'о' => 'o',
            'р' => 'p',
            'х' => 'x',
            other => other,
        })
        .collect()
}

fn parse_numeric_value(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .replace('%', "")
        .replace('$', "")
        .replace('€', "")
        .replace('£', "")
        .replace(',', "")
        .replace('−', "-");
    cleaned.parse::<f64>().ok()
}

/// Clean-room Chart-to-Data reconstructor: clusters OCR boxes into title, Y-axis ticks,
/// X-axis category labels, and data labels, combining them with detected bar rectangles
/// to output a structured table and CSV.
pub fn reconstruct_chart_from_ocr(
    ocr_boxes: &[OcrTextBox],
    rects: &[DetectedRect],
) -> ReconstructedChart {
    let normalized_boxes: Vec<OcrTextBox> = ocr_boxes
        .iter()
        .map(|b| {
            let mut copy = b.clone();
            copy.text = normalize_ocr_text(&b.text);
            copy
        })
        .collect();
    let ocr_boxes = normalized_boxes.as_slice();
    if ocr_boxes.is_empty() && rects.is_empty() {
        return ReconstructedChart {
            chart_type: "unknown".to_string(),
            title: String::new(),
            categories: Vec::new(),
            series: Vec::new(),
            csv: "Category\n".to_string(),
        };
    }

    let min_x = ocr_boxes
        .iter()
        .map(|b| b.x)
        .chain(rects.iter().map(|r| r.x))
        .fold(f64::INFINITY, f64::min);
    let max_x = ocr_boxes
        .iter()
        .map(|b| b.x + b.width)
        .chain(rects.iter().map(|r| r.x + r.width))
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = ocr_boxes
        .iter()
        .map(|b| b.y)
        .chain(rects.iter().map(|r| r.y))
        .fold(f64::INFINITY, f64::min);
    let max_y = ocr_boxes
        .iter()
        .map(|b| b.bottom())
        .chain(rects.iter().map(|r| r.bottom()))
        .fold(f64::NEG_INFINITY, f64::max);

    let span_x = (max_x - min_x).max(1.0);
    let span_y = (max_y - min_y).max(1.0);

    // 1. Identify title (highest non-numeric box in top 18% of chart, or sole box)
    let mut title = String::new();
    let mut title_idx: Option<usize> = None;
    for (i, b) in ocr_boxes.iter().enumerate() {
        let rel_cy = (b.cy() - min_y) / span_y;
        let is_top = ocr_boxes.len() == 1 || rel_cy <= 0.18;
        if is_top && parse_numeric_value(&b.text).is_none() {
            if title_idx.map_or(true, |ti| b.y < ocr_boxes[ti].y) {
                title_idx = Some(i);
                title = b.text.trim().to_string();
            }
        }
    }

    // 2. Partition remaining boxes into Y-axis numeric ticks, X-axis category labels, and data labels
    let mut y_ticks: Vec<(f64, f64)> = Vec::new(); // (cy, value)
    let mut x_labels: Vec<&OcrTextBox> = Vec::new();
    let mut data_labels: Vec<(&OcrTextBox, f64)> = Vec::new();

    for (i, b) in ocr_boxes.iter().enumerate() {
        if Some(i) == title_idx {
            continue;
        }
        let rel_x = (b.cx() - min_x) / span_x;
        let rel_y = (b.cy() - min_y) / span_y;
        if let Some(val) = parse_numeric_value(&b.text) {
            if rel_x <= 0.16 && rel_y >= 0.12 && rel_y <= 0.90 {
                y_ticks.push((b.cy(), val));
            } else {
                data_labels.push((b, val));
            }
        } else if rel_y >= 0.78 {
            x_labels.push(b);
        }
    }

    x_labels.sort_by(|a, b| a.cx().total_cmp(&b.cx()));

    // 3. Sort bars left-to-right and pair with closest X category & data label / Y-axis scale
    let mut sorted_rects = rects.to_vec();
    sorted_rects.sort_by(|a, b| a.cx().total_cmp(&b.cx()));

    // Estimate value from Y-axis linear mapping if at least 2 ticks exist
    let y_scale = if y_ticks.len() >= 2 {
        y_ticks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (top_y, top_val) = y_ticks.first().copied().unwrap();
        let (bot_y, bot_val) = y_ticks.last().copied().unwrap();
        if (bot_y - top_y).abs() > 1e-3 {
            Some((top_y, top_val, bot_y, bot_val))
        } else {
            None
        }
    } else {
        None
    };

    let categories: Vec<String> = if !x_labels.is_empty() {
        x_labels.iter().map(|b| b.text.trim().to_string()).collect()
    } else if !sorted_rects.is_empty() {
        (1..=sorted_rects.len()).map(|i| format!("Cat {i}")).collect()
    } else {
        (1..=data_labels.len()).map(|i| format!("Item {i}")).collect()
    };

    let values: Vec<f64> = if !sorted_rects.is_empty() {
        sorted_rects
            .iter()
            .map(|r| {
                // Prefer a data label directly aligned above/inside the bar
                if let Some((_, val)) = data_labels
                    .iter()
                    .min_by(|(a, _), (b, _)| (a.cx() - r.cx()).abs().total_cmp(&(b.cx() - r.cx()).abs()))
                    .filter(|(lbl, _)| (lbl.cx() - r.cx()).abs() <= r.width.max(span_x * 0.08))
                {
                    return (*val * 100.0).round() / 100.0;
                }
                // Otherwise project bar top onto Y-axis linear scale
                if let Some((top_y, top_val, bot_y, bot_val)) = y_scale {
                    let t = (bot_y - r.y) / (bot_y - top_y);
                    let est = bot_val + t * (top_val - bot_val);
                    return (est * 100.0).round() / 100.0;
                }
                (r.height * 100.0).round() / 100.0
            })
            .collect()
    } else {
        data_labels.sort_by(|(a, _), (b, _)| a.cx().total_cmp(&b.cx()));
        data_labels.iter().map(|(_, v)| *v).collect()
    };

    let series_name = "Series 1".to_string();
    let mut csv = format!("Category,{series_name}\n");
    for (idx, cat) in categories.iter().enumerate() {
        let v = values.get(idx).copied().unwrap_or(0.0);
        csv.push_str(&format!("{cat},{v}\n"));
    }

    ReconstructedChart {
        chart_type: if !sorted_rects.is_empty() { "column" } else { "series" }.to_string(),
        title,
        categories,
        series: vec![ReconstructedSeries {
            name: series_name,
            values,
        }],
        csv,
    }
}
