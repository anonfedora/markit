//! Generates the markit app icon: a photo glyph (sun + mountains) with a
//! translucent corner badge composited using the crate's own `composite`
//! function — the logo literally wears the product's own watermark.
//!
//! Run: cargo run --example generate_logo -p markit-core -- <output.png>

use image::{imageops::FilterType, Rgba, RgbaImage};
use imageproc::drawing::{draw_filled_circle_mut, draw_filled_rect_mut, draw_polygon_mut};
use imageproc::point::Point;
use imageproc::rect::Rect;
use markit_core::{composite, Placement};

// Rendered 4x oversized, then downsampled for free anti-aliasing.
const SIZE: u32 = 4096;

fn main() {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "markit-logo-1024.png".to_string());

    let bg = Rgba([11, 15, 26, 255]); // deep navy, matches the app's bg-neutral-950
    let card = Rgba([37, 99, 235, 255]); // blue-600, matches the app's primary button
    let mountain_far = Rgba([29, 78, 216, 255]);
    let mountain_near = Rgba([23, 55, 150, 255]);
    let sun = Rgba([253, 230, 138, 255]); // amber-200

    let mut canvas = RgbaImage::from_pixel(SIZE, SIZE, bg);

    let inset = (SIZE as f32 * 0.20) as i32;
    let card_size = SIZE as i32 - inset * 2;
    draw_filled_rect_mut(
        &mut canvas,
        Rect::at(inset, inset).of_size(card_size as u32, card_size as u32),
        card,
    );

    let sun_r = (card_size as f32 * 0.13) as i32;
    let sun_cx = inset + (card_size as f32 * 0.32) as i32;
    let sun_cy = inset + (card_size as f32 * 0.30) as i32;
    draw_filled_circle_mut(&mut canvas, (sun_cx, sun_cy), sun_r, sun);

    let base_y = inset + card_size - (card_size as f32 * 0.14) as i32;
    let tri_far = [
        Point::new(
            inset + (card_size as f32 * 0.38) as i32,
            base_y,
        ),
        Point::new(
            inset + (card_size as f32 * 0.68) as i32,
            inset + (card_size as f32 * 0.40) as i32,
        ),
        Point::new(
            inset + (card_size as f32 * 0.95) as i32,
            base_y,
        ),
    ];
    draw_polygon_mut(&mut canvas, &tri_far, mountain_far);

    let tri_near = [
        Point::new(
            inset + (card_size as f32 * 0.05) as i32,
            base_y,
        ),
        Point::new(
            inset + (card_size as f32 * 0.42) as i32,
            inset + (card_size as f32 * 0.28) as i32,
        ),
        Point::new(
            inset + (card_size as f32 * 0.72) as i32,
            base_y,
        ),
    ];
    draw_polygon_mut(&mut canvas, &tri_near, mountain_near);

    // Corner "watermark" badge: a translucent white disc, stamped using
    // the real compositing code from this crate, at bottom-right.
    let badge_size = (card_size as f32 * 0.52) as u32;
    let mut badge = RgbaImage::from_pixel(badge_size, badge_size, Rgba([0, 0, 0, 0]));
    draw_filled_circle_mut(
        &mut badge,
        (badge_size as i32 / 2, badge_size as i32 / 2),
        (badge_size as f32 * 0.46) as i32,
        Rgba([255, 255, 255, 235]),
    );
    // A small checkmark-ish tick inside the badge, in the card's blue.
    let tick = [
        Point::new((badge_size as f32 * 0.30) as i32, (badge_size as f32 * 0.52) as i32),
        Point::new((badge_size as f32 * 0.45) as i32, (badge_size as f32 * 0.68) as i32),
        Point::new((badge_size as f32 * 0.72) as i32, (badge_size as f32 * 0.32) as i32),
        Point::new((badge_size as f32 * 0.66) as i32, (badge_size as f32 * 0.28) as i32),
        Point::new((badge_size as f32 * 0.45) as i32, (badge_size as f32 * 0.56) as i32),
        Point::new((badge_size as f32 * 0.36) as i32, (badge_size as f32 * 0.46) as i32),
    ];
    draw_polygon_mut(&mut badge, &tick, card);

    composite(
        &mut canvas,
        &badge,
        &Placement {
            x_pct: 0.80,
            y_pct: 0.80,
            scale_pct: badge_size as f32 / SIZE as f32,
            opacity: 1.0,
        },
    );

    let final_image = image::imageops::resize(&canvas, 1024, 1024, FilterType::Lanczos3);
    final_image.save(&output).expect("failed to save logo");
    println!("wrote {output}");
}
