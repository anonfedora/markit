//! Exercises the exact code path the "Watermark files" button in the UI
//! triggers — `run_batch_with_backend` plus sidecar resolution — against
//! real image and video files. This is the GUI's run_batch command minus
//! the AppHandle/IPC plumbing, which can't be driven by clicking in a
//! test (and which this binary deliberately never links against at all —
//! see `run_batch_with_backend`'s own doc comment).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use markit_batch::JobEvent;
use markit_core::{Placement, WatermarkSource};
use markit_desktop_lib::{run_batch_with_backend, sidecar_or_path};
use markit_video::Ffmpeg;

fn test_backend() -> Arc<Ffmpeg> {
    Arc::new(Ffmpeg {
        ffmpeg_bin: sidecar_or_path("ffmpeg"),
        ffprobe_bin: sidecar_or_path("ffprobe"),
    })
}

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok()
}

fn run_ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(args)
        .status()
        .expect("failed to spawn ffmpeg for test fixture generation");
    assert!(status.success(), "ffmpeg fixture generation failed: {args:?}");
}

fn probe_dims(path: &Path) -> (u32, u32) {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe should run");
    let s = String::from_utf8_lossy(&out.stdout);
    let mut parts = s.trim().split(',');
    (
        parts.next().unwrap().parse().unwrap(),
        parts.next().unwrap().parse().unwrap(),
    )
}

#[test]
fn run_batch_end_to_end_with_real_image_and_video() {
    if !ffmpeg_available() {
        eprintln!("skipping: no ffmpeg on PATH to generate test fixtures");
        return;
    }

    // Sanity check sidecar resolution first: this test binary runs from
    // target/debug/deps/, so this also proves the "deps" directory
    // special-case climbs back out to where the sidecar is actually staged.
    let resolved = sidecar_or_path("ffmpeg");
    if resolved == "ffmpeg" {
        eprintln!(
            "note: no sidecar staged on this machine (run scripts/fetch-ffmpeg.sh) — \
             falling back to a bare PATH lookup for this run"
        );
    } else {
        assert!(
            PathBuf::from(&resolved).is_file(),
            "resolved sidecar path should exist: {resolved}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    let photo = in_dir.join("photo.jpg");
    let clip = in_dir.join("clip.mp4");
    let logo = dir.path().join("logo.png");

    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=640x480",
        "-frames:v",
        "1",
        photo.to_str().unwrap(),
    ]);
    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=green:s=320x240:d=1",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        clip.to_str().unwrap(),
    ]);
    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=white:s=100x40",
        "-vf",
        "format=rgba,colorchannelmixer=aa=0.8",
        "-frames:v",
        "1",
        logo.to_str().unwrap(),
    ]);

    let events = Arc::new(Mutex::new(Vec::new()));
    let events_sink = events.clone();

    let summary = run_batch_with_backend(
        test_backend(),
        vec![photo.clone(), clip.clone()],
        WatermarkSource::Image(logo),
        out_dir.clone(),
        Placement {
            x_pct: 0.5,
            y_pct: 0.9,
            scale_pct: 0.25,
            opacity: 0.85,
        },
        95,
        markit_batch::CancelHandle::new(),
        move |event| events_sink.lock().unwrap().push(event),
    )
    .expect("batch should succeed");

    assert_eq!(summary.total, 2);
    assert_eq!(summary.succeeded, 2);
    assert_eq!(summary.failed, 0);

    // Dimensions preserved end to end, through the actual command path.
    assert_eq!(probe_dims(&out_dir.join("photo.jpg")), (640, 480));
    assert_eq!(probe_dims(&out_dir.join("clip.mp4")), (320, 240));

    let events = events.lock().unwrap();
    let done_count = events
        .iter()
        .filter(|e| matches!(e, JobEvent::Done { .. }))
        .count();
    assert_eq!(done_count, 2, "expected a Done event per file: {events:?}");
}

#[test]
fn run_batch_with_text_watermark() {
    if !ffmpeg_available() {
        eprintln!("skipping: no ffmpeg on PATH to generate test fixtures");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    let photo = in_dir.join("photo.jpg");
    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=teal:s=800x600",
        "-frames:v",
        "1",
        photo.to_str().unwrap(),
    ]);

    let summary = run_batch_with_backend(
        test_backend(),
        vec![photo.clone()],
        WatermarkSource::Text(markit_core::TextWatermark {
            text: "© Test\nSecond line".to_string(),
            family: markit_core::FontFamily::Sans,
            bold: true,
            italic: false,
            color: [255, 255, 255],
        }),
        out_dir.clone(),
        Placement {
            x_pct: 0.5,
            y_pct: 0.85,
            scale_pct: 0.4,
            opacity: 0.9,
        },
        95,
        markit_batch::CancelHandle::new(),
        |_| {},
    )
    .expect("batch should succeed");

    assert_eq!(summary.succeeded, 1);
    assert_eq!(probe_dims(&out_dir.join("photo.jpg")), (800, 600));
}

#[test]
fn run_batch_sync_honors_cancellation() {
    if !ffmpeg_available() {
        eprintln!("skipping: no ffmpeg on PATH to generate test fixtures");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let in_dir = dir.path().join("in");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&in_dir).unwrap();

    let logo = dir.path().join("logo.png");
    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=white:s=100x40",
        "-vf",
        "format=rgba,colorchannelmixer=aa=0.8",
        "-frames:v",
        "1",
        logo.to_str().unwrap(),
    ]);

    let photo = in_dir.join("photo.jpg");
    run_ffmpeg(&[
        "-y",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=400x300",
        "-frames:v",
        "1",
        photo.to_str().unwrap(),
    ]);

    let cancel = markit_batch::CancelHandle::new();
    cancel.cancel();

    let summary = run_batch_with_backend(
        test_backend(),
        vec![photo],
        WatermarkSource::Image(logo),
        out_dir.clone(),
        Placement::default(),
        95,
        cancel,
        |_| {},
    )
    .expect("a cancelled batch still returns a summary, not an error");

    assert_eq!(summary.cancelled, 1);
    assert_eq!(summary.succeeded, 0);
    assert!(!out_dir.join("photo.jpg").exists());
}
