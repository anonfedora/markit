use image::{Rgba, RgbaImage};
use markit_core::{composite, render_text_watermark, FontFamily, Placement, TextWatermark};

fn main() {
    let samples = [
        (FontFamily::Sans, false, false, "© Markit Studio\nSample Preview", [255, 255, 255]),
        (FontFamily::Sans, true, true, "Bold Italic Sans", [255, 255, 255]),
        (FontFamily::Serif, false, false, "Est. 2024", [20, 20, 20]),
        (FontFamily::Serif, true, true, "Bold Italic Serif", [20, 20, 20]),
        (FontFamily::Mono, false, false, "DRAFT // NOT FINAL", [0, 200, 120]),
        (FontFamily::Mono, true, false, "Bold Mono", [0, 200, 120]),
        (FontFamily::Display, false, false, "Sunset Photography", [255, 200, 60]),
        (FontFamily::LibreFranklin, true, false, "Libre Franklin Bold", [255, 255, 255]),
        (FontFamily::Raleway, false, false, "Raleway Regular", [255, 255, 255]),
        (FontFamily::Raleway, true, false, "Raleway \"Bold\" (SemiBold)", [255, 255, 255]),
    ];

    for (family, bold, italic, text, color) in samples {
        let watermark = render_text_watermark(&TextWatermark {
            text: text.to_string(),
            family,
            bold,
            italic,
            color,
        });
        let name = format!("/tmp/text-preview-{family:?}-b{bold}-i{italic}.png");
        watermark.save(&name).unwrap();
        println!("wrote {name} ({}x{})", watermark.width(), watermark.height());

        // Also composite onto a realistic mid-gray "photo" background so the
        // watermark's visibility/anti-aliasing can be judged the way it'll
        // actually be seen, at the same relative scale the app uses.
        let mut base = RgbaImage::from_pixel(1600, 1067, Rgba([120, 120, 120, 255]));
        composite(
            &mut base,
            &watermark,
            &Placement {
                x_pct: 0.5,
                y_pct: 0.9,
                scale_pct: 0.3,
                opacity: 0.9,
            },
        );
        let composited_name = format!("/tmp/text-preview-{family:?}-b{bold}-i{italic}-composited.png");
        base.save(&composited_name).unwrap();
        println!("wrote {composited_name}");
    }
}
