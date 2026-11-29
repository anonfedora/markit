//! Animated GIF/WebP handling, and HEIC decoding. The GIF fixture is
//! built in-process (via `image`'s own GifEncoder — no external tool
//! needed, portable to any machine running `cargo test`). The WebP and
//! HEIC fixtures are tiny real files committed under `tests/fixtures/`
//! (produced once with `img2webp` and macOS `sips` respectively) since
//! `image` can't encode either format itself to build one on the fly.

use image::codecs::gif::{GifDecoder, GifEncoder};
use image::{AnimationDecoder, Delay, Frame, Rgba, RgbaImage};
use markit_core::{watermark_bytes, MarkitError, Placement};
use std::io::Cursor;

fn solid_frame(w: u32, h: u32, color: Rgba<u8>, delay_ms: u32) -> Frame {
    Frame::from_parts(
        RgbaImage::from_pixel(w, h, color),
        0,
        0,
        Delay::from_numer_denom_ms(delay_ms, 1),
    )
}

fn build_test_gif(frames: Vec<Frame>) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    GifEncoder::new(&mut out).encode_frames(frames).unwrap();
    out.into_inner()
}

#[test]
fn animated_gif_watermarks_every_frame_and_keeps_delays() {
    let source = build_test_gif(vec![
        solid_frame(40, 30, Rgba([255, 0, 0, 255]), 100),
        solid_frame(40, 30, Rgba([0, 255, 0, 255]), 200),
        solid_frame(40, 30, Rgba([0, 0, 255, 255]), 300),
    ]);

    let watermark = RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 255]));
    let (out_bytes, format) = watermark_bytes(&source, &watermark, &Placement::default(), 95).unwrap();
    assert_eq!(format, image::ImageFormat::Gif);

    let decoded_frames = GifDecoder::new(Cursor::new(&out_bytes))
        .unwrap()
        .into_frames()
        .collect_frames()
        .unwrap();

    assert_eq!(decoded_frames.len(), 3, "all 3 frames should survive the round-trip");

    let expected_delays_ms = [100u32, 200, 300];
    for (frame, expected_ms) in decoded_frames.iter().zip(expected_delays_ms) {
        let buf = frame.buffer();
        assert_eq!((buf.width(), buf.height()), (40, 30), "canvas size preserved");

        let (actual_num, actual_denom) = frame.delay().numer_denom_ms();
        assert_eq!(actual_num as f64 / actual_denom as f64, expected_ms as f64, "delay preserved");

        // The watermark (default placement: bottom-center) should have left
        // visible white-ish ink somewhere in the lower-middle region of
        // every frame, not just the first.
        let sample = buf.get_pixel(20, 27);
        assert!(
            sample.0[0] > 150 && sample.0[1] > 150 && sample.0[2] > 150,
            "expected watermark ink near the bottom-center of every frame, got {sample:?}"
        );
    }
}

#[test]
fn animated_webp_is_skipped_not_flattened_or_failed() {
    let source = include_bytes!("fixtures/animated.webp");
    let watermark = RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255]));

    let result = watermark_bytes(source, &watermark, &Placement::default(), 95);

    assert!(
        matches!(result, Err(MarkitError::AnimatedWebpUnsupported)),
        "expected AnimatedWebpUnsupported, got {result:?}"
    );
}

#[test]
fn static_webp_still_watermarks_normally() {
    // A single-frame WebP (the common case) must still go through the
    // normal static-image path — only genuinely animated WebP is skipped.
    let mut source = Cursor::new(Vec::new());
    let frame = RgbaImage::from_pixel(50, 40, Rgba([20, 30, 40, 255]));
    frame
        .write_to(&mut source, image::ImageFormat::WebP)
        .unwrap();

    let watermark = RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255]));
    let (out_bytes, format) =
        watermark_bytes(source.get_ref(), &watermark, &Placement::default(), 95).unwrap();

    assert_eq!(format, image::ImageFormat::WebP);
    let decoded = image::load_from_memory(&out_bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (50, 40));
}

#[test]
fn heic_decodes_watermarks_and_comes_out_as_jpeg() {
    // `image` has no HEIC decoder at all, so this exercises the separate
    // `libheif`-backed path. The fixture (50x40, built with macOS `sips`
    // from the project's own logo asset) is a real HEIC file, not a
    // synthetic one — `image` can't produce HEIC bytes to test against
    // since it can't encode the format either.
    let source = include_bytes!("fixtures/sample.heic");
    let watermark = RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255]));

    let (out_bytes, format) =
        watermark_bytes(source, &watermark, &Placement::default(), 95).unwrap();

    assert_eq!(
        format,
        image::ImageFormat::Jpeg,
        "HEIC has no viable re-encode path, so output is always JPEG"
    );
    let decoded = image::load_from_memory(&out_bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (50, 40));
}
