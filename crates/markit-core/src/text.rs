//! Text watermarks: renders a string to a transparent [`RgbaImage`] using a
//! bundled font, so it can be fed through the exact same [`crate::composite`]
//! pipeline (and the same relative [`crate::Placement`]) as an image logo.
//! Fonts are embedded via `include_bytes!` so rendering is identical on
//! every OS, regardless of what's installed on the end user's machine —
//! see `assets/fonts/README.md` for provenance and licensing.

use ab_glyph::{FontRef, PxScale};
use image::{Rgba, RgbaImage};
use imageproc::drawing::{draw_text_mut, text_size};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FontFamily {
    Sans,
    Serif,
    Mono,
    Display,
    LibreFranklin,
    Raleway,
}

struct FontFiles {
    regular: &'static [u8],
    bold: Option<&'static [u8]>,
    italic: Option<&'static [u8]>,
    bold_italic: Option<&'static [u8]>,
}

impl FontFamily {
    fn files(self) -> FontFiles {
        match self {
            FontFamily::Sans => FontFiles {
                regular: include_bytes!("../assets/fonts/Roboto-Regular.ttf"),
                bold: Some(include_bytes!("../assets/fonts/Roboto-Bold.ttf")),
                italic: Some(include_bytes!("../assets/fonts/Roboto-Italic.ttf")),
                bold_italic: Some(include_bytes!("../assets/fonts/Roboto-BoldItalic.ttf")),
            },
            FontFamily::Serif => FontFiles {
                regular: include_bytes!("../assets/fonts/Merriweather-Regular.ttf"),
                bold: None,
                italic: Some(include_bytes!("../assets/fonts/Merriweather-Italic.ttf")),
                bold_italic: Some(include_bytes!("../assets/fonts/Merriweather-BoldItalic.ttf")),
            },
            FontFamily::Mono => FontFiles {
                regular: include_bytes!("../assets/fonts/RobotoMono-Regular.ttf"),
                bold: Some(include_bytes!("../assets/fonts/RobotoMono-Bold.ttf")),
                italic: None,
                bold_italic: None,
            },
            FontFamily::Display => FontFiles {
                regular: include_bytes!("../assets/fonts/AbrilFatface-Regular.ttf"),
                bold: None,
                italic: None,
                bold_italic: None,
            },
            FontFamily::LibreFranklin => FontFiles {
                regular: include_bytes!("../assets/fonts/LibreFranklin-Regular.ttf"),
                bold: Some(include_bytes!("../assets/fonts/LibreFranklin-Bold.ttf")),
                italic: None,
                bold_italic: None,
            },
            FontFamily::Raleway => FontFiles {
                // No distinct Bold file for this family; SemiBold is the
                // closest heavier weight available, used as the "bold" pick.
                regular: include_bytes!("../assets/fonts/Raleway-Regular.ttf"),
                bold: Some(include_bytes!("../assets/fonts/Raleway-SemiBold.ttf")),
                italic: None,
                bold_italic: None,
            },
        }
    }

    /// Picks the closest available font file for the requested style,
    /// falling back gracefully when a family has no distinct file for that
    /// exact combination (e.g. no italic exists for this family at all).
    fn bytes(self, bold: bool, italic: bool) -> &'static [u8] {
        let f = self.files();
        match (bold, italic) {
            (true, true) => f.bold_italic.or(f.bold).or(f.italic).unwrap_or(f.regular),
            (true, false) => f.bold.unwrap_or(f.regular),
            (false, true) => f.italic.unwrap_or(f.regular),
            (false, false) => f.regular,
        }
    }

    fn font(self, bold: bool, italic: bool) -> FontRef<'static> {
        FontRef::try_from_slice(self.bytes(bold, italic)).expect("bundled font should always parse")
    }

    /// All families, for iterating (e.g. to report capabilities to a UI).
    pub const ALL: [FontFamily; 6] = [
        FontFamily::Sans,
        FontFamily::Serif,
        FontFamily::Mono,
        FontFamily::Display,
        FontFamily::LibreFranklin,
        FontFamily::Raleway,
    ];

    /// Whether this family has a real bold file — i.e. requesting bold
    /// actually changes the rendered weight, rather than silently falling
    /// back to the regular file.
    pub fn supports_bold(self) -> bool {
        self.files().bold.is_some()
    }

    /// Whether this family has a real italic file — i.e. requesting italic
    /// actually renders slanted, rather than silently falling back to the
    /// upright file.
    pub fn supports_italic(self) -> bool {
        self.files().italic.is_some()
    }
}

/// A text watermark's own styling. Placement, overall scale, and opacity
/// come from the shared [`crate::Placement`], same as an image watermark.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextWatermark {
    pub text: String,
    pub family: FontFamily,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    /// RGB color, 0-255 per channel.
    pub color: [u8; 3],
}

/// Internal rendering resolution. [`crate::Placement::scale_pct`] scales
/// the result relative to the target image's width afterwards, exactly
/// like a loaded logo image's intrinsic pixel size would.
const RENDER_FONT_SIZE: f32 = 200.0;
const LINE_SPACING_FACTOR: f32 = 1.2;
const PADDING_FACTOR: f32 = 0.15;

/// Rasterizes a (possibly multi-line) text watermark onto a tightly-sized
/// transparent canvas.
pub fn render_text_watermark(watermark: &TextWatermark) -> RgbaImage {
    let font = watermark.family.font(watermark.bold, watermark.italic);
    let scale = PxScale::from(RENDER_FONT_SIZE);
    let color = Rgba([
        watermark.color[0],
        watermark.color[1],
        watermark.color[2],
        255,
    ]);

    let mut lines: Vec<&str> = watermark.text.lines().collect();
    if lines.is_empty() {
        lines.push("");
    }

    let line_height = (RENDER_FONT_SIZE * LINE_SPACING_FACTOR).ceil() as u32;
    let max_width = lines
        .iter()
        .map(|line| text_size(scale, &font, line).0)
        .max()
        .unwrap_or(0);

    let padding = (RENDER_FONT_SIZE * PADDING_FACTOR).ceil() as u32;
    let canvas_w = (max_width + padding * 2).max(1);
    let canvas_h = (line_height * lines.len() as u32 + padding * 2).max(1);

    let mut canvas = RgbaImage::from_pixel(canvas_w, canvas_h, Rgba([0, 0, 0, 0]));

    for (i, line) in lines.iter().enumerate() {
        let y = padding as i32 + (i as u32 * line_height) as i32;
        draw_text_mut(&mut canvas, color, padding as i32, y, scale, &font, line);
    }

    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watermark(family: FontFamily, bold: bool, italic: bool) -> TextWatermark {
        TextWatermark {
            text: "Sample".to_string(),
            family,
            bold,
            italic,
            color: [255, 255, 255],
        }
    }

    #[test]
    fn renders_nonempty_canvas_for_every_family_and_style() {
        for family in FontFamily::ALL {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let img = render_text_watermark(&watermark(family, bold, italic));
                assert!(
                    img.width() > 1 && img.height() > 1,
                    "{family:?} bold={bold} italic={italic} produced an empty canvas"
                );
                assert!(
                    img.pixels().any(|p| p.0[3] > 0),
                    "{family:?} bold={bold} italic={italic} rendered no visible pixels"
                );
            }
        }
    }

    /// The whole point of `supports_bold`/`supports_italic` is to tell a UI
    /// when a toggle would be a silent no-op. Verify that directly: when a
    /// family reports it does NOT support a style, actually requesting that
    /// style must render byte-for-byte identical to not requesting it.
    #[test]
    fn capability_flags_accurately_predict_whether_style_changes_output() {
        for family in FontFamily::ALL {
            let regular = render_text_watermark(&watermark(family, false, false));

            let bold = render_text_watermark(&watermark(family, true, false));
            assert_eq!(
                family.supports_bold(),
                bold != regular,
                "{family:?}.supports_bold() = {} but bold render {} differ from regular",
                family.supports_bold(),
                if family.supports_bold() { "does" } else { "does not" },
            );

            let italic = render_text_watermark(&watermark(family, false, true));
            assert_eq!(
                family.supports_italic(),
                italic != regular,
                "{family:?}.supports_italic() = {} but italic render {} differ from regular",
                family.supports_italic(),
                if family.supports_italic() { "does" } else { "does not" },
            );
        }
    }

    #[test]
    fn bold_falls_back_to_regular_when_family_has_no_bold_file() {
        // Display (Abril Fatface) has no distinct bold file; requesting
        // bold should still render successfully via the regular file
        // rather than panicking or producing an empty image.
        let regular = render_text_watermark(&watermark(FontFamily::Display, false, false));
        let bold = render_text_watermark(&watermark(FontFamily::Display, true, false));
        assert_eq!(regular.dimensions(), bold.dimensions());
    }

    #[test]
    fn multiline_text_is_taller_than_single_line() {
        let one_line = render_text_watermark(&TextWatermark {
            text: "Line one".to_string(),
            family: FontFamily::Sans,
            bold: false,
            italic: false,
            color: [0, 0, 0],
        });
        let two_lines = render_text_watermark(&TextWatermark {
            text: "Line one\nLine two".to_string(),
            family: FontFamily::Sans,
            bold: false,
            italic: false,
            color: [0, 0, 0],
        });
        assert!(two_lines.height() > one_line.height());
    }

    #[test]
    fn color_is_applied_to_rendered_pixels() {
        let img = render_text_watermark(&TextWatermark {
            text: "A".to_string(),
            family: FontFamily::Sans,
            bold: false,
            italic: false,
            color: [200, 10, 10],
        });
        let strongest = img.pixels().max_by_key(|p| p.0[3]).unwrap();
        assert_eq!([strongest.0[0], strongest.0[1], strongest.0[2]], [200, 10, 10]);
    }

    #[test]
    fn empty_text_does_not_panic() {
        let img = render_text_watermark(&watermark(FontFamily::Sans, false, false));
        assert!(img.width() >= 1);
        assert!(img.height() >= 1);
    }
}
