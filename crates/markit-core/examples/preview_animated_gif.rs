use image::codecs::gif::{GifDecoder, GifEncoder};
use image::{AnimationDecoder, Delay, Frame, Rgba, RgbaImage};
use markit_core::{load_watermark, watermark_bytes, Placement};
use std::io::Cursor;
use std::path::PathBuf;

fn solid_frame(w: u32, h: u32, color: Rgba<u8>) -> Frame {
    Frame::from_parts(
        RgbaImage::from_pixel(w, h, color),
        0,
        0,
        Delay::from_numer_denom_ms(300, 1),
    )
}

fn main() {
    let source_frames = vec![
        solid_frame(300, 200, Rgba([200, 60, 60, 255])),
        solid_frame(300, 200, Rgba([60, 200, 60, 255])),
        solid_frame(300, 200, Rgba([60, 60, 200, 255])),
    ];
    let mut source = Cursor::new(Vec::new());
    GifEncoder::new(&mut source)
        .encode_frames(source_frames)
        .unwrap();

    let watermark_path: PathBuf = std::env::args().nth(1).expect("usage: preview_animated_gif <logo.png>").into();
    let watermark = load_watermark(&watermark_path).unwrap();

    let (out_bytes, _) = watermark_bytes(
        source.get_ref(),
        &watermark,
        &Placement { x_pct: 0.5, y_pct: 0.85, scale_pct: 0.35, opacity: 0.9 },
        95,
    )
    .unwrap();

    std::fs::write("/tmp/animated-preview.gif", &out_bytes).unwrap();
    println!("wrote /tmp/animated-preview.gif");

    let frames = GifDecoder::new(Cursor::new(&out_bytes))
        .unwrap()
        .into_frames()
        .collect_frames()
        .unwrap();
    for (i, frame) in frames.iter().enumerate() {
        frame.buffer().save(format!("/tmp/animated-preview-frame{i}.png")).unwrap();
        println!("wrote /tmp/animated-preview-frame{i}.png");
    }
}
