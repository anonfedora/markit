use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use markit_batch::{run_batch, BatchConfig, CancelHandle, JobEvent};
use markit_core::{FontFamily, Placement, TextWatermark, WatermarkSource};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum FontArg {
    Sans,
    Serif,
    Mono,
    Display,
    LibreFranklin,
    Raleway,
}

impl From<FontArg> for FontFamily {
    fn from(f: FontArg) -> Self {
        match f {
            FontArg::Sans => FontFamily::Sans,
            FontArg::Serif => FontFamily::Serif,
            FontArg::Mono => FontFamily::Mono,
            FontArg::Display => FontFamily::Display,
            FontArg::LibreFranklin => FontFamily::LibreFranklin,
            FontArg::Raleway => FontFamily::Raleway,
        }
    }
}

fn parse_hex_color(s: &str) -> Result<[u8; 3], String> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return Err(format!("color must be 6 hex digits (e.g. ffffff), got {s:?}"));
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string());
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// Batch watermark images and videos.
#[derive(Parser, Debug)]
#[command(name = "markit", version)]
struct Args {
    /// Directory containing images/videos to watermark.
    #[arg(long)]
    input: PathBuf,

    /// PNG logo with a transparent background. Mutually exclusive with --text.
    #[arg(long, conflicts_with = "text")]
    watermark: Option<PathBuf>,

    /// Render this text as the watermark instead of an image logo. Use \n
    /// for multiple lines.
    #[arg(long, conflicts_with = "watermark")]
    text: Option<String>,

    /// Font for --text (ignored otherwise).
    #[arg(long, value_enum, default_value_t = FontArg::Sans)]
    font: FontArg,

    /// Use the bold weight, where the font has one (ignored without --text).
    #[arg(long)]
    bold: bool,

    /// Use the italic style, where the font has one (ignored without --text).
    #[arg(long)]
    italic: bool,

    /// Text color as a hex RGB string, e.g. ffffff (ignored without --text).
    #[arg(long, default_value = "ffffff")]
    color: String,

    /// Directory to write watermarked files into.
    #[arg(long)]
    output: PathBuf,

    /// Horizontal center of the watermark, as a fraction of width (0.0-1.0).
    #[arg(long, default_value_t = 0.5)]
    x: f32,

    /// Vertical center of the watermark, as a fraction of height (0.0-1.0).
    #[arg(long, default_value_t = 0.92)]
    y: f32,

    /// Watermark width as a fraction of the media's width (0.0-1.0).
    #[arg(long, default_value_t = 0.18)]
    scale: f32,

    /// Watermark opacity (0.0-1.0).
    #[arg(long, default_value_t = 1.0)]
    opacity: f32,

    /// JPEG re-encode quality (1-100).
    #[arg(long, default_value_t = markit_core::DEFAULT_JPEG_QUALITY)]
    jpeg_quality: u8,
}

fn main() {
    let args = Args::parse();

    let inputs: Vec<PathBuf> = match std::fs::read_dir(&args.input) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect(),
        Err(e) => {
            eprintln!("could not read input directory {:?}: {e}", args.input);
            std::process::exit(1);
        }
    };

    if inputs.is_empty() {
        eprintln!("no files found in {:?}", args.input);
        std::process::exit(1);
    }

    let watermark = match (args.watermark, args.text) {
        (Some(path), None) => WatermarkSource::Image(path),
        (None, Some(text)) => {
            let color = parse_hex_color(&args.color).unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(1);
            });
            WatermarkSource::Text(TextWatermark {
                text,
                family: args.font.into(),
                bold: args.bold,
                italic: args.italic,
                color,
            })
        }
        (Some(_), Some(_)) => unreachable!("clap's conflicts_with prevents both being set"),
        (None, None) => {
            eprintln!("either --watermark <path> or --text <string> is required");
            std::process::exit(1);
        }
    };

    let config = BatchConfig {
        watermark,
        placement: Placement {
            x_pct: args.x,
            y_pct: args.y,
            scale_pct: args.scale,
            opacity: args.opacity,
        },
        output_dir: args.output,
        jpeg_quality: args.jpeg_quality,
        ..BatchConfig::default()
    };

    println!("Processing {} file(s)...", inputs.len());

    let summary = run_batch(&inputs, &config, CancelHandle::new(), |event| match event {
        JobEvent::Started { path } => println!("  started  {}", path.display()),
        JobEvent::Progress { path, fraction } => {
            println!("  progress {} {:.0}%", path.display(), fraction * 100.0)
        }
        JobEvent::Done { path, .. } => println!("  done     {}", path.display()),
        JobEvent::Failed { path, error } => eprintln!("  failed   {} ({error})", path.display()),
        JobEvent::Skipped { path, reason } => {
            println!("  skipped  {} ({reason})", path.display())
        }
        JobEvent::Cancelled { path } => println!("  cancelled {}", path.display()),
    });

    match summary {
        Ok(summary) => {
            println!(
                "Done: {} succeeded, {} failed, {} skipped, {} cancelled (of {} total).",
                summary.succeeded, summary.failed, summary.skipped, summary.cancelled, summary.total
            );
            if summary.failed > 0 {
                std::process::exit(1);
            }
        }
        Err(e) => {
            eprintln!("batch failed: {e}");
            std::process::exit(1);
        }
    }
}
