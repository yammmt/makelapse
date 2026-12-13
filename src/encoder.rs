use crate::images::{self, Photo, Sequence};
use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, SecondsFormat};
use serde::Deserialize;
use std::{
    io::Write,
    os::fd::AsRawFd,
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

unsafe extern "C" {
    fn set_movie_birthtime(fd: i32, seconds: i64) -> i32;
}

fn set_created(file: &std::fs::File, date: DateTime<FixedOffset>) -> Result<(), String> {
    // SAFETY: the open file owns this descriptor throughout the synchronous call.
    if unsafe { set_movie_birthtime(file.as_raw_fd(), date.timestamp()) } != 0 {
        return Err(format!(
            "ファイルの作成日時を設定できません。{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn capture_time(photo: &Photo, settings: &Settings) -> Option<DateTime<FixedOffset>> {
    if !settings.metadata {
        return None;
    }
    let date =
        NaiveDateTime::parse_from_str(photo.date.as_deref()?.trim(), "%Y:%m:%d %H:%M:%S").ok()?;
    match photo.offset.as_deref().map(str::trim) {
        None | Some("") => Some(date.and_local_timezone(Local).single()?.fixed_offset()),
        Some(offset) => date
            .and_local_timezone(offset.parse::<FixedOffset>().ok()?)
            .single(),
    }
}

fn tags(
    photo: &Photo,
    settings: &Settings,
    captured: Option<DateTime<FixedOffset>>,
) -> Vec<String> {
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
        if let Some(date) = captured {
            add(
                "creationdate",
                &date.to_rfc3339_opts(SecondsFormat::Secs, false),
            );
        }
    }
    if settings.gps
        && let Some(location) = &photo.location
    {
        add("location.ISO6709", location);
    }
    if let Some(date) = captured {
        tags.push(format!(
            "creation_time={}",
            date.to_utc().to_rfc3339_opts(SecondsFormat::Secs, true)
        ));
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
    let captured = capture_time(&sequence.first, settings);
    for tag in tags(&sequence.first, settings, captured) {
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
    if let Some(date) = captured {
        set_created(temp.as_file(), date)?;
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
            tags(&photo, &opts, capture_time(&photo, &opts)),
            [
                "com.apple.quicktime.creationdate=2026-12-12T20:46:44+09:00",
                "creation_time=2026-12-12T11:46:44Z"
            ]
        );
        opts.metadata = false;
        assert!(capture_time(&photo, &opts).is_none());
        assert!(tags(&photo, &opts, None).is_empty());
        opts.gps = true;
        assert!(tags(&photo, &opts, None)[0].contains("ISO6709"));
    }

    #[test]
    fn finder_creation_time_survives_publish() {
        let dir = tempfile::tempdir().unwrap();
        let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let date = DateTime::parse_from_rfc3339("2020-01-01T01:00:00+09:00").unwrap();
        set_created(temp.as_file(), date).unwrap();
        let dest = dir.path().join("test.mov");
        temp.persist_noclobber(&dest).unwrap();
        let created = dest.metadata().unwrap().created().unwrap();
        assert_eq!(created, std::time::SystemTime::from(date));
    }

    #[test]
    fn handles_missing_or_invalid_exif_dates() {
        let opts = Settings {
            fps: 30,
            original: false,
            metadata: true,
            gps: false,
        };
        let mut photo = Photo::default();
        assert!(capture_time(&photo, &opts).is_none());
        photo.date = Some("0000:00:00 00:00:00".into());
        assert!(capture_time(&photo, &opts).is_none());
        photo.date = Some("2020:01:01 12:00:00".into());
        let date = capture_time(&photo, &opts).unwrap();
        assert_eq!(date.with_timezone(&Local).naive_local(), date.naive_local());
        photo.offset = Some("+29:00".into());
        assert!(capture_time(&photo, &opts).is_none());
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
