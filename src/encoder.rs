use crate::images::{self, Photo, Sequence};
use serde::Deserialize;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Deserialize)]
pub struct Settings {
    pub fps: u32,
    pub original: bool,
    pub metadata: bool,
    pub gps: bool,
}

fn tags(photo: &Photo, settings: &Settings) -> Vec<String> {
    let mut tags = Vec::new();
    let mut add = |key: &str, value: &str| {
        tags.push(format!("com.apple.quicktime.{key}={}", value.trim()));
    };
    if settings.metadata {
        if let Some(make) = &photo.make {
            add("make", make);
        }
        if let Some(model) = &photo.model {
            add("model", model);
        }
        if let Some(date) = &photo.date
            && let Some((day, time)) = date.split_once(' ')
        {
            let offset = photo.offset.as_deref().unwrap_or("");
            add(
                "creationdate",
                &format!("{}T{time}{offset}", day.replace(':', "-")),
            );
        }
    }
    if settings.gps
        && let Some(location) = &photo.location
    {
        add("location.ISO6709", location);
    }
    tags
}

pub fn encode(
    ffmpeg: &Path,
    sequence: &Sequence,
    settings: &Settings,
    dest: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(usize),
) -> Result<(), String> {
    if !matches!(settings.fps, 24 | 30 | 60) {
        return Err("FPS が不正です".into());
    }
    if dest.exists() {
        return Err("同名のファイルがあります。保存先を変更してください".into());
    }
    if !dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mov"))
    {
        return Err("拡張子を .mov にしてください".into());
    }
    let size = if settings.original {
        sequence.original
    } else {
        sequence.hd
    };
    let [w, h] = size;
    if size.iter().any(|n| *n == 0 || n % 2 != 0 || *n > 16384) || w * h > 64_000_000 {
        return Err("この解像度では出力できません。幅・高さが偶数の画像を使用してください".into());
    }
    let temp = tempfile::Builder::new()
        .prefix(".makelapse-")
        .tempfile_in(dest.parent().ok_or("保存先が不正です")?)
        .map_err(|e| e.to_string())?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "rawvideo",
        "-pixel_format",
        "bgra",
        "-video_size",
        &format!("{w}x{h}"),
        "-framerate",
        &settings.fps.to_string(),
        "-i",
        "pipe:0",
        "-an",
        "-pix_fmt",
        "nv12",
        "-c:v",
        "hevc_videotoolbox",
        "-allow_sw",
        "1",
        "-q:v",
        "70",
        "-tag:v",
        "hvc1",
        "-movflags",
        "+use_metadata_tags",
        "-f",
        "mov",
    ]);
    for tag in tags(&sequence.first, settings) {
        cmd.arg("-metadata").arg(tag);
    }
    let mut child = cmd
        .arg(temp.path())
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("FFmpeg の起動に失敗しました。{e}"))?;
    let mut input = child.stdin.take().unwrap();
    let log = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || std::io::read_to_string(log).unwrap_or_default());
    let mut pixels = vec![0; w * h * 4];
    let result = sequence.files.iter().enumerate().try_for_each(|(i, path)| {
        if cancel.load(Ordering::Relaxed) {
            return Err("作成を中止しました".to_owned());
        }
        images::render(path, size, &mut pixels)?;
        input.write_all(&pixels).map_err(|e| e.to_string())?;
        progress(i + 1);
        Ok(())
    });
    drop(input);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let log = errors.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        return Err("作成を中止しました".into());
    }
    if !status.success() && !log.is_empty() {
        return Err(format!("動画の変換に失敗しました。{log}"));
    }
    result?;
    if !status.success() {
        return Err(format!("FFmpeg が終了しました。{status}"));
    }
    temp.persist_noclobber(dest).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_and_location_are_independent() {
        let photo = Photo {
            date: Some("2026:12:12 20:46:44".into()),
            offset: Some("+09:00".into()),
            location: Some("+00.000000+000.000000/".into()),
            ..Default::default()
        };
        let mut opts = Settings {
            fps: 30,
            original: false,
            metadata: true,
            gps: false,
        };
        assert_eq!(
            tags(&photo, &opts),
            ["com.apple.quicktime.creationdate=2026-12-12T20:46:44+09:00"]
        );
        opts.metadata = false;
        assert!(tags(&photo, &opts).is_empty());
        opts.gps = true;
        assert!(tags(&photo, &opts)[0].contains("ISO6709"));
    }

    #[test]
    fn refuses_to_replace_an_existing_movie() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("existing.mov");
        std::fs::write(&dest, b"existing").unwrap();
        let seq = images::scan(Path::new("icons")).unwrap();
        let opts = Settings {
            fps: 24,
            original: false,
            metadata: false,
            gps: false,
        };
        let err = encode(
            Path::new("unused"),
            &seq,
            &opts,
            &dest,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("同名"));
        assert_eq!(std::fs::read(dest).unwrap(), b"existing");
    }

    #[test]
    #[ignore = "requires local photos and VideoToolbox"]
    fn local_movie() {
        let seq = images::scan(Path::new(&std::env::var("PHOTOS").unwrap())).unwrap();
        let opts = Settings {
            fps: std::env::var("FPS").unwrap_or("30".into()).parse().unwrap(),
            original: std::env::var_os("ORIGINAL").is_some(),
            metadata: true,
            gps: false,
        };
        encode(
            Path::new("target/release/ffmpeg"),
            &seq,
            &opts,
            Path::new(&std::env::var("MOVIE").unwrap()),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
    }
}
