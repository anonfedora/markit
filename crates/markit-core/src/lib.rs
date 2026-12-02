//! Image watermark compositing: overlays a logo onto an image at a
//! relative (percentage-based) position so the same placement works
//! across a batch of images with different dimensions.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{
    imageops::{resize, FilterType},
    DynamicImage, ImageDecoder, ImageFormat, Rgba, RgbaImage,
};
use serde::{Deserialize, Serialize};

mod text;
pub use text::{render_text_watermark, FontFamily, TextWatermark};

#[derive(Debug, thiserror::Error)]
pub enum MarkitError {
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not determine image format for this file")]
    UnknownFormat,
    /// The `image` crate's WebP encoder can only write a single static
    /// frame — there's no animated WebP re-encoding support to fall back
    /// to, so this is surfaced distinctly (callers should skip the file
    /// with this message rather than silently flattening the animation
    /// into a still image, or treating it as an unexpected failure).
    #[error("animated WebP watermarking isn't supported (only static WebP images are)")]
    AnimatedWebpUnsupported,
    #[cfg(not(target_os = "android"))]
    #[error("HEIC/HEIF decoding failed: {0}")]
    Heic(#[from] libheif_rs::HeifError),
    #[cfg(not(target_os = "android"))]
    #[error("HEIC/HEIF image has no decodable pixel data")]
    HeicNoPixelData,
    /// On Android, HEIC bytes should never reach this crate — the Android
    /// plugin decodes HEIC (via the platform's own BitmapFactory) before
    /// handing bytes over. This is a defensive backstop, not an expected
    /// path.
    #[cfg(target_os = "android")]
    #[error("HEIC/HEIF must be decoded by the platform before reaching markit-core on Android")]
    HeicNotSupportedHere,
}

/// Watermark placement, expressed as fractions of the target image's
/// dimensions so one setting applies consistently across a batch of
/// differently-sized images.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Placement {
    /// Horizontal center of the watermark, as a fraction of image width (0.0-1.0).
    pub x_pct: f32,
    /// Vertical center of the watermark, as a fraction of image height (0.0-1.0).
    pub y_pct: f32,
    /// Watermark width as a fraction of the image width (0.0-1.0); height scales to match.
    pub scale_pct: f32,
    /// Opacity multiplier applied on top of the watermark's own alpha channel (0.0-1.0).
    pub opacity: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            x_pct: 0.5,
            y_pct: 0.92,
            scale_pct: 0.18,
            opacity: 1.0,
        }
    }
}

/// JPEG re-encode quality (1-100). Other formats are re-encoded losslessly.
pub const DEFAULT_JPEG_QUALITY: u8 = 95;

pub fn load_watermark(path: &Path) -> Result<RgbaImage, MarkitError> {
    Ok(image::open(path)?.to_rgba8())
}

/// Where the watermark overlay comes from. A batch run resolves this once
/// into an [`RgbaImage`] via [`load_watermark_image`], then feeds that same
/// bitmap through [`composite`] (and, for video, writes it out as a PNG for
/// ffmpeg's overlay filter) regardless of which variant produced it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WatermarkSource {
    Image(std::path::PathBuf),
    Text(TextWatermark),
}

pub fn load_watermark_image(source: &WatermarkSource) -> Result<RgbaImage, MarkitError> {
    match source {
        WatermarkSource::Image(path) => load_watermark(path),
        WatermarkSource::Text(text) => Ok(render_text_watermark(text)),
    }
}

/// Composites `watermark` onto `base` in place, following `placement`.
pub fn composite(base: &mut RgbaImage, watermark: &RgbaImage, placement: &Placement) {
    let (base_w, base_h) = (base.width() as f32, base.height() as f32);

    let target_w = (base_w * placement.scale_pct.clamp(0.0, 1.0)).max(1.0) as u32;
    let aspect = watermark.height() as f32 / watermark.width() as f32;
    let target_h = ((target_w as f32) * aspect).max(1.0) as u32;

    let resized = if (target_w, target_h) == (watermark.width(), watermark.height()) {
        watermark.clone()
    } else {
        resize(watermark, target_w, target_h, FilterType::Lanczos3)
    };

    let center_x = base_w * placement.x_pct.clamp(0.0, 1.0);
    let center_y = base_h * placement.y_pct.clamp(0.0, 1.0);
    let top_left_x = (center_x - target_w as f32 / 2.0)
        .round()
        .clamp(0.0, (base_w - target_w as f32).max(0.0)) as i64;
    let top_left_y = (center_y - target_h as f32 / 2.0)
        .round()
        .clamp(0.0, (base_h - target_h as f32).max(0.0)) as i64;

    let opacity = placement.opacity.clamp(0.0, 1.0);

    for (wx, wy, wp) in resized.enumerate_pixels() {
        let bx = top_left_x + wx as i64;
        let by = top_left_y + wy as i64;
        if bx < 0 || by < 0 || bx >= base.width() as i64 || by >= base.height() as i64 {
            continue;
        }
        let alpha = (wp.0[3] as f32 / 255.0) * opacity;
        if alpha <= 0.0 {
            continue;
        }
        let base_px = base.get_pixel(bx as u32, by as u32);
        let blended = blend(*base_px, *wp, alpha);
        base.put_pixel(bx as u32, by as u32, blended);
    }
}

fn blend(base: Rgba<u8>, over: Rgba<u8>, alpha: f32) -> Rgba<u8> {
    let mut out = [0u8; 4];
    for c in 0..3 {
        let b = base.0[c] as f32;
        let o = over.0[c] as f32;
        out[c] = (o * alpha + b * (1.0 - alpha)).round().clamp(0.0, 255.0) as u8;
    }
    out[3] = base.0[3];
    Rgba(out)
}

/// Watermarks an in-memory image, preserving its original format and
/// dimensions. Returns the encoded bytes and the detected format (so the
/// caller can pick a matching file extension).
pub fn watermark_bytes(
    source: &[u8],
    watermark: &RgbaImage,
    placement: &Placement,
    jpeg_quality: u8,
) -> Result<(Vec<u8>, ImageFormat), MarkitError> {
    // HEIC/HEIF (the format iPhones save photos in) isn't a format the
    // `image` crate can decode at all — `guess_format` wouldn't recognize
    // it, so it's sniffed and handled separately, via `libheif`, before
    // falling through to the normal dispatch below. There's no encoder
    // story for HEIC worth having (it needs an HEVC encoder, which is
    // heavy and poorly supported across platforms), so the watermarked
    // result is always written out as JPEG instead of round-tripping the
    // original format.
    if is_heic(source) {
        return watermark_heic(source, watermark, placement, jpeg_quality);
    }

    let format = image::guess_format(source)?;

    // GIF frames are watermarked individually and re-encoded as a new
    // animated GIF — every file in the batch gets the full `composite`
    // treatment, not just its first frame.
    if format == ImageFormat::Gif {
        return watermark_animated_gif(source, watermark, placement);
    }
    // WebP can be animated too, but the `image` crate's WebP encoder only
    // supports writing a single static frame — there's no way to
    // re-encode the animation at all. Surface this distinctly so callers
    // skip the file with a clear reason instead of silently flattening
    // the animation into a still image.
    if format == ImageFormat::WebP && is_animated_webp(source)? {
        return Err(MarkitError::AnimatedWebpUnsupported);
    }

    // A phone camera JPEG is usually stored exactly as the sensor captured
    // it (landscape pixel data) with an EXIF `Orientation` tag telling
    // viewers to rotate it for display — `load_from_memory_with_format`
    // decodes the raw, *unrotated* pixels and ignores that tag entirely.
    // Compositing onto that raw buffer places the watermark correctly
    // relative to the stored (landscape) pixels but wrong relative to
    // what every viewer actually displays (portrait) — and since the
    // encoders below don't write an orientation tag of their own, the
    // output has no way to self-correct either: confirmed on real
    // portrait phone photos coming out sideways, watermark included.
    // Reading the tag and physically rotating the decoded pixels to match
    // (rather than trying to preserve and re-write the tag) means the
    // output needs no orientation metadata to display correctly.
    let mut decoder = image::ImageReader::with_format(Cursor::new(source), format).into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = DynamicImage::from_decoder(decoder)?;
    decoded.apply_orientation(orientation);
    let had_alpha = decoded.color().has_alpha();

    let mut base = decoded.to_rgba8();
    composite(&mut base, watermark, placement);

    let mut out = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            // JPEG has no alpha channel; flatten onto the original RGB first.
            let rgb = DynamicImage::ImageRgba8(base).to_rgb8();
            let mut encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, jpeg_quality);
            encoder.encode_image(&rgb)?;
        }
        other if !had_alpha => {
            // Don't introduce an alpha channel the source never had.
            DynamicImage::ImageRgba8(base).to_rgb8().write_to(&mut out, other)?;
        }
        other => {
            base.write_to(&mut out, other)?;
        }
    }

    Ok((out.into_inner(), format))
}

/// Sniffs for an ISOBMFF `ftyp` box whose brand marks this as HEIC/HEIF
/// (the format iPhones save photos in). The `image` crate has no concept
/// of this format at all, so it's never reached by `guess_format`.
fn is_heic(source: &[u8]) -> bool {
    if source.len() < 12 || &source[4..8] != b"ftyp" {
        return false;
    }
    matches!(
        &source[8..12],
        b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"hevm" | b"hevs" | b"mif1" | b"msf1"
    )
}

#[cfg(not(target_os = "android"))]
fn decode_heic(source: &[u8]) -> Result<RgbaImage, MarkitError> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};

    let ctx = HeifContext::read_from_bytes(source)?;
    let handle = ctx.primary_image_handle()?;
    let width = handle.width();
    let height = handle.height();

    let lib_heif = LibHeif::new();
    let image = lib_heif.decode(&handle, ColorSpace::Rgb(RgbChroma::Rgba), None)?;
    let planes = image.planes();
    let plane = planes.interleaved.ok_or(MarkitError::HeicNoPixelData)?;

    let mut buf = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height as usize {
        let start = row * plane.stride;
        buf.extend_from_slice(&plane.data[start..start + width as usize * 4]);
    }

    RgbaImage::from_raw(width, height, buf).ok_or(MarkitError::HeicNoPixelData)
}

#[cfg(not(target_os = "android"))]
fn watermark_heic(
    source: &[u8],
    watermark: &RgbaImage,
    placement: &Placement,
    jpeg_quality: u8,
) -> Result<(Vec<u8>, ImageFormat), MarkitError> {
    let mut base = decode_heic(source)?;
    composite(&mut base, watermark, placement);
    let rgb = DynamicImage::ImageRgba8(base).to_rgb8();
    let mut out = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, jpeg_quality);
    encoder.encode_image(&rgb)?;
    Ok((out.into_inner(), ImageFormat::Jpeg))
}

/// On Android, HEIC bytes should never reach `watermark_bytes` — the
/// Android plugin decodes HEIC itself (via `BitmapFactory`) before handing
/// bytes to this crate. This is a defensive backstop, not an expected path.
#[cfg(target_os = "android")]
fn watermark_heic(
    _source: &[u8],
    _watermark: &RgbaImage,
    _placement: &Placement,
    _jpeg_quality: u8,
) -> Result<(Vec<u8>, ImageFormat), MarkitError> {
    Err(MarkitError::HeicNotSupportedHere)
}

#[cfg(not(target_os = "android"))]
fn load_heic_bytes(source: &[u8]) -> Result<DynamicImage, MarkitError> {
    Ok(DynamicImage::ImageRgba8(decode_heic(source)?))
}

#[cfg(target_os = "android")]
fn load_heic_bytes(_source: &[u8]) -> Result<DynamicImage, MarkitError> {
    Err(MarkitError::HeicNotSupportedHere)
}

/// Decodes any image this crate can watermark — including HEIC/HEIF,
/// which `image::load_from_memory` doesn't know about — into a
/// [`DynamicImage`]. Shared by watermarking and by callers (e.g. the
/// desktop app's file preview) that just need the decoded pixels.
pub fn load_image_bytes(source: &[u8]) -> Result<DynamicImage, MarkitError> {
    if is_heic(source) {
        load_heic_bytes(source)
    } else {
        Ok(image::load_from_memory(source)?)
    }
}

fn is_animated_webp(source: &[u8]) -> Result<bool, MarkitError> {
    use image::codecs::webp::WebPDecoder;
    Ok(WebPDecoder::new(Cursor::new(source))?.has_animation())
}

/// Decodes every frame of a GIF (each already composited onto the full
/// canvas, with disposal methods resolved, by `image`'s GIF animation
/// decoder — not a cropped per-frame sub-rectangle), watermarks each one
/// with the same [`composite`]/[`Placement`] as a still image, and
/// re-encodes the result as a new animated GIF with the original delays
/// preserved.
fn watermark_animated_gif(
    source: &[u8],
    watermark: &RgbaImage,
    placement: &Placement,
) -> Result<(Vec<u8>, ImageFormat), MarkitError> {
    use image::codecs::gif::{GifDecoder, GifEncoder};
    use image::{AnimationDecoder, Frame};

    let decoder = GifDecoder::new(Cursor::new(source))?;
    let frames = decoder.into_frames().collect_frames()?;

    let mut out_frames = Vec::with_capacity(frames.len());
    for frame in frames {
        let delay = frame.delay();
        let mut buffer = frame.into_buffer();
        composite(&mut buffer, watermark, placement);
        out_frames.push(Frame::from_parts(buffer, 0, 0, delay));
    }

    let mut out = Cursor::new(Vec::new());
    GifEncoder::new(&mut out).encode_frames(out_frames)?;

    Ok((out.into_inner(), ImageFormat::Gif))
}

/// Watermarks a file on disk, writing the result next to `output_path`.
/// `output_path` should already carry the correct extension for the
/// detected format (see [`watermark_bytes`]'s returned [`ImageFormat`]
/// if you need to pick one dynamically) — the one exception is a HEIC/HEIF
/// input, which always comes out as JPEG (there's no HEIC encoder story
/// worth having), so `output_path`'s extension is corrected to `.jpg`
/// regardless of what was passed in. The actual path written to is
/// returned alongside the format, since it may differ from `output_path`
/// for that reason.
pub fn watermark_file(
    input_path: &Path,
    watermark: &RgbaImage,
    placement: &Placement,
    output_path: &Path,
    jpeg_quality: u8,
) -> Result<(PathBuf, ImageFormat), MarkitError> {
    let source = std::fs::read(input_path)?;
    let (bytes, format) = watermark_bytes(&source, watermark, placement, jpeg_quality)?;
    let output_path = if is_heic(&source) {
        output_path.with_extension("jpg")
    } else {
        output_path.to_path_buf()
    };
    std::fs::write(&output_path, bytes)?;
    Ok((output_path, format))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgba(w: u32, h: u32, px: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(w, h, px)
    }

    #[test]
    fn composite_preserves_dimensions() {
        let mut base = solid_rgba(400, 200, Rgba([10, 10, 10, 255]));
        let watermark = solid_rgba(100, 50, Rgba([255, 255, 255, 255]));
        let placement = Placement::default();

        composite(&mut base, &watermark, &placement);

        assert_eq!(base.width(), 400);
        assert_eq!(base.height(), 200);
    }

    #[test]
    fn composite_places_watermark_near_bottom_center() {
        let mut base = solid_rgba(400, 200, Rgba([0, 0, 0, 255]));
        let watermark = solid_rgba(40, 20, Rgba([255, 0, 0, 255]));
        let placement = Placement::default(); // x: 0.5, y: 0.92

        composite(&mut base, &watermark, &placement);

        // Center of the image should remain untouched...
        assert_eq!(*base.get_pixel(200, 10), Rgba([0, 0, 0, 255]));
        // ...while a point under the watermark's expected position picks up its color.
        let expect_x = 200u32;
        let expect_y = (200.0 * 0.92) as u32;
        assert_eq!(*base.get_pixel(expect_x, expect_y), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn zero_opacity_leaves_image_untouched() {
        let mut base = solid_rgba(100, 100, Rgba([5, 5, 5, 255]));
        let watermark = solid_rgba(100, 100, Rgba([255, 255, 255, 255]));
        let placement = Placement {
            x_pct: 0.5,
            y_pct: 0.5,
            scale_pct: 1.0,
            opacity: 0.0,
        };

        composite(&mut base, &watermark, &placement);

        assert_eq!(*base.get_pixel(50, 50), Rgba([5, 5, 5, 255]));
    }

    #[test]
    fn roundtrip_png_preserves_dimensions_and_format() {
        let img = DynamicImage::ImageRgba8(solid_rgba(64, 48, Rgba([1, 2, 3, 255])));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();

        let watermark = solid_rgba(10, 10, Rgba([255, 255, 255, 255]));
        let (bytes, format) = watermark_bytes(
            buf.get_ref(),
            &watermark,
            &Placement::default(),
            DEFAULT_JPEG_QUALITY,
        )
        .unwrap();

        assert_eq!(format, ImageFormat::Png);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 64);
        assert_eq!(decoded.height(), 48);
    }

    #[test]
    fn does_not_add_alpha_channel_to_opaque_source() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 32, image::Rgb([9, 9, 9])));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();

        let watermark = solid_rgba(8, 8, Rgba([255, 255, 255, 255]));
        let (bytes, _) =
            watermark_bytes(buf.get_ref(), &watermark, &Placement::default(), DEFAULT_JPEG_QUALITY)
                .unwrap();

        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(!decoded.color().has_alpha());
    }

    /// Encodes a plain JPEG and splices a minimal EXIF `APP1` segment
    /// right after the SOI marker, carrying just one IFD entry: tag
    /// `0x0112` (Orientation), type `3` (SHORT), the given value. Real
    /// phone camera JPEGs carry exactly this tag — this builds a
    /// deliberately minimal one instead of depending on a real sample
    /// file, so the test exercises exactly the one thing in question.
    fn jpeg_with_exif_orientation(img: &RgbaImage, orientation: u16) -> Vec<u8> {
        let mut plain = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img.clone()).to_rgb8().write_to(&mut plain, ImageFormat::Jpeg).unwrap();
        let plain = plain.into_inner();
        assert_eq!(&plain[0..2], &[0xFF, 0xD8], "not a JPEG (missing SOI marker)");

        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0"); // little-endian TIFF header
        tiff.extend_from_slice(&8u32.to_le_bytes()); // offset of first IFD
        tiff.extend_from_slice(&1u16.to_le_bytes()); // one IFD entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // tag: Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // type: SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // count: 1
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]); // SHORT value is padded to 4 bytes
        tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD

        let mut app1_payload = Vec::new();
        app1_payload.extend_from_slice(b"Exif\0\0");
        app1_payload.extend_from_slice(&tiff);

        let mut app1 = Vec::new();
        app1.extend_from_slice(&[0xFF, 0xE1]);
        app1.extend_from_slice(&((app1_payload.len() + 2) as u16).to_be_bytes());
        app1.extend_from_slice(&app1_payload);

        let mut out = Vec::new();
        out.extend_from_slice(&plain[0..2]); // SOI
        out.extend_from_slice(&app1);
        out.extend_from_slice(&plain[2..]); // everything else, unchanged
        out
    }

    #[test]
    fn respects_exif_orientation_when_compositing_jpeg() {
        // A landscape source: a real portrait phone photo stored exactly
        // this way (sensor-orientation pixels) plus an EXIF tag saying
        // "rotate 90° clockwise to display" is exactly the shape that
        // triggered real sideways-photo output.
        let img = solid_rgba(20, 10, Rgba([10, 10, 10, 255]));
        let watermark = solid_rgba(4, 4, Rgba([255, 255, 255, 255]));

        let untagged = jpeg_with_exif_orientation(&img, 1); // 1 = no transform
        let (untagged_out, _) =
            watermark_bytes(&untagged, &watermark, &Placement::default(), DEFAULT_JPEG_QUALITY).unwrap();
        let untagged_decoded = image::load_from_memory(&untagged_out).unwrap();
        assert_eq!((untagged_decoded.width(), untagged_decoded.height()), (20, 10));

        let rotated = jpeg_with_exif_orientation(&img, 6); // 6 = rotate 90° CW
        let (rotated_out, _) =
            watermark_bytes(&rotated, &watermark, &Placement::default(), DEFAULT_JPEG_QUALITY).unwrap();
        let rotated_decoded = image::load_from_memory(&rotated_out).unwrap();
        // If the orientation tag were ignored (the bug), this would still
        // come out 20x10 — physically rotating the pixels to match what
        // every viewer displays means the output itself is 10x20.
        assert_eq!((rotated_decoded.width(), rotated_decoded.height()), (10, 20));
    }
}
