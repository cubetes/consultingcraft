//! ConsultingCraft chart color palette and WCAG 2.1 contrast utilities.

pub const DEFAULT_SERIES_PALETTE: &[u32] = &[
    0x1B365D, // Brand Navy
    0x00A896, // Teal
    0xD97706, // Amber
    0x2E75B6, // Steel Blue
    0xDC2626, // Crimson
    0x15803D, // Forest
    0x475569, // Slate
    0x94A3B8, // Mist Slate
];

pub const TEXT_DARK_RGB: u32 = 0x0F172A;
pub const TEXT_LIGHT_RGB: u32 = 0xFFFFFF;
pub const TEXT_MUTED_RGB: u32 = 0x475569;
pub const AXIS_LINE_RGB: u32 = 0xCBD5E1;
pub const GRID_LINE_RGB: u32 = 0xE2E8F0;
pub const LEADER_LINE_RGB: u32 = 0x64748B;

pub(crate) fn srgb_to_linear(channel_u8: u8) -> f64 {
    let c = channel_u8 as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(rgb: u32) -> f64 {
    let r = srgb_to_linear(((rgb >> 16) & 0xFF) as u8);
    let g = srgb_to_linear(((rgb >> 8) & 0xFF) as u8);
    let b = srgb_to_linear((rgb & 0xFF) as u8);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast_ratio(a_rgb: u32, b_rgb: u32) -> f64 {
    let la = relative_luminance(a_rgb);
    let lb = relative_luminance(b_rgb);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The color, darkened as far as small text on white needs.
pub fn readable_on_white(rgb: u32) -> u32 {
    readable_on(rgb, TEXT_LIGHT_RGB)
}

/// The color, darker on a light ground or lighter on a dark one, as far as small text on it needs.
pub fn readable_on(rgb: u32, ground: u32) -> u32 {
    away_from(rgb, ground, 4.5)
}

/// How far a shape is from the ground at least. Dark on dark is told apart less well than pale on white.
pub fn least_on(ground: u32) -> f64 {
    let is_light = contrast_ratio(ground, 0) >= contrast_ratio(ground, TEXT_LIGHT_RGB);
    if is_light { 1.4 } else { 2.2 }
}

/// The color, as far from the ground as a shape needs.
pub fn seen_on(rgb: u32, ground: u32) -> u32 {
    away_from(rgb, ground, least_on(ground))
}

fn away_from(rgb: u32, ground: u32, least: f64) -> u32 {
    let is_light = contrast_ratio(ground, 0) >= contrast_ratio(ground, TEXT_LIGHT_RGB);
    let step = |v: u32| if is_light { v * 24 / 25 } else { 255 - (255 - v) * 24 / 25 };
    let next = |rgb: u32| [16, 8, 0].iter().fold(0, |out, shift| out | step(rgb >> shift & 0xFF) << shift);
    let last = if is_light { TEXT_DARK_RGB } else { TEXT_LIGHT_RGB };
    std::iter::successors(Some(rgb), |c| Some(next(*c))).take(200).find(|c| contrast_ratio(*c, ground) >= least).unwrap_or(last)
}

/// Returns pure white (`0xFFFFFF`) or dark slate (`0x0F172A`), whichever has higher WCAG contrast
/// against `fill_rgb`.
pub fn pick_contrast_text_rgb(fill_rgb: u32) -> u32 {
    let white_cr = contrast_ratio(fill_rgb, TEXT_LIGHT_RGB);
    let dark_cr = contrast_ratio(fill_rgb, TEXT_DARK_RGB);
    if white_cr >= dark_cr {
        TEXT_LIGHT_RGB
    } else {
        TEXT_DARK_RGB
    }
}

/// The same, and pure black where neither of the two can be read well enough.
pub fn text_on(fill_rgb: u32) -> u32 {
    let usual = pick_contrast_text_rgb(fill_rgb);
    if contrast_ratio(usual, fill_rgb) >= 4.5 { usual } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_contrast_auto_pick_selects_legible_foreground() {
        assert_eq!(pick_contrast_text_rgb(0x1B365D), TEXT_LIGHT_RGB);
        assert_eq!(pick_contrast_text_rgb(0x0F172A), TEXT_LIGHT_RGB);
        assert_eq!(pick_contrast_text_rgb(0xFFFFFF), TEXT_DARK_RGB);
        assert_eq!(pick_contrast_text_rgb(0xE2E8F0), TEXT_DARK_RGB);
        assert_eq!(pick_contrast_text_rgb(0xFBBF24), TEXT_DARK_RGB);
        for &bg in DEFAULT_SERIES_PALETTE {
            let fg = pick_contrast_text_rgb(bg);
            assert!(contrast_ratio(bg, fg) >= 3.0, "low contrast for #{bg:06X} -> #{fg:06X}");
        }
    }
}
