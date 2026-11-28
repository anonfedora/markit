use std::path::PathBuf;

use clap::Parser;
use markit_batch::{run_batch, BatchConfig, JobEvent};
use markit_core::Placement;

/// Batch watermark images and videos.
#[derive(Parser, Debug)]
#[command(name = "markit", version)]
struct Args {
    /// Directory containing images/videos to watermark.
    #[arg(long)]
    input: PathBuf,

    /// PNG logo with a transparent background.
    #[arg(long)]
    watermark: PathBuf,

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

    let config = BatchConfig {
        watermark_path: args.watermark,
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

    let summary = run_batch(&inputs, &config, |event| match event {
        JobEvent::Started { path } => println!("  started  {}", path.display()),
        JobEvent::Progress { path, fraction } => {
            println!("  progress {} {:.0}%", path.display(), fraction * 100.0)
        }
        JobEvent::Done { path, .. } => println!("  done     {}", path.display()),
        JobEvent::Failed { path, error } => eprintln!("  failed   {} ({error})", path.display()),
        JobEvent::Skipped { path, reason } => {
            println!("  skipped  {} ({reason})", path.display())
        }
    });

    match summary {
        Ok(summary) => {
            println!(
                "Done: {} succeeded, {} failed, {} skipped (of {} total).",
                summary.succeeded, summary.failed, summary.skipped, summary.total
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
