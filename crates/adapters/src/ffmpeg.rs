//! FFmpeg로 소리의 정보를 읽고 OGG(Vorbis)로 바꾼다. 영상에서는 그림을 꺼낸다.

use std::{
    ffi::{OsStr, OsString},
    fs,
    path::Path,
    time::Duration,
};

use serde::Deserialize;
use studio_core::{AppError, AudioInfo, Cancel, ErrorCode, Result, VideoInfo};

use crate::process::{Run, run};

/// 우리가 판정한 형식을 FFmpeg의 이름으로 바꾼다. 내용을 보고 고르게 두면 재생 목록처럼 다른 파일을
/// 여는 형식으로 읽을 수 있다.
fn demuxer(format: &str) -> &str {
    match format {
        "m4a" | "mp4" => "mov",
        "webm" => "matroska",
        other => other,
    }
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Stream {
    codec_name: Option<String>,
    codec_tag_string: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    color_space: Option<String>,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
}

/// 파일 탓이면 파일 오류로 바꾼다. 프로그램을 다시 고르거나 다시 시도해도 달라지지 않는다.
fn blame(e: AppError) -> AppError {
    match e.detail {
        Some(said) if e.code == ErrorCode::ToolFailed && said.contains("Invalid data found") => {
            AppError::new(ErrorCode::FileTruncated).with_detail(said)
        }
        detail => AppError { detail, ..e },
    }
}

fn unsupported(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::FormatUnsupported).with_detail(why)
}

/// `ffmpeg` 옆에 있는 `ffprobe`에게 첫 소리나 영상의 정보와 파일의 길이(초)를 묻는다.
fn ask(
    ffmpeg: &Path,
    (file, format): (&Path, &str),
    (which, entries): (&str, &str),
    cancel: &Cancel,
) -> Result<(Option<Stream>, Option<f64>)> {
    let entries = format!("stream={entries}:format=duration");
    let mut input = OsString::from("file:");
    input.push(file);
    let args = [
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-select_streams",
        which,
        "-show_entries",
        &entries,
        "-of",
        "json",
        "-f",
        demuxer(format),
        "-i",
    ];
    let args: Vec<_> = args
        .iter()
        .map(OsStr::new)
        .chain([input.as_os_str()])
        .collect();
    let said = run(&Run {
        exe: &ffmpeg.with_file_name("ffprobe.exe"),
        args: &args,
        dir: &std::env::temp_dir(),
        limit: Duration::from_secs(60),
        cancel,
        tick: &|| {},
    })
    .map_err(blame)?;
    let said: Said = serde_json::from_str(&said)?;
    let seconds = said.format.and_then(|f| f.duration?.parse::<f64>().ok());
    Ok((
        said.streams.into_iter().next(),
        seconds.filter(|s| *s > 0.0),
    ))
}

/// 길이, 채널 수, 표본율을 읽는다.
pub fn probe(ffmpeg: &Path, file: &Path, format: &str, cancel: &Cancel) -> Result<AudioInfo> {
    let entries = "codec_name,codec_tag_string,sample_rate,channels";
    let (stream, seconds) = ask(ffmpeg, (file, format), ("a:0", entries), cancel)?;
    let stream = stream.ok_or_else(|| unsupported("소리가 들어 있지 않습니다"))?;
    if stream.codec_tag_string.as_deref() == Some("drms") {
        return Err(unsupported(
            "DRM으로 잠겨 있어 다른 프로그램이 읽을 수 없습니다",
        ));
    }
    if format == "ogg" && stream.codec_name.as_deref() != Some("vorbis") {
        return Err(unsupported("Vorbis가 아닙니다"));
    }
    let rate = stream.sample_rate.as_ref().and_then(|r| r.parse().ok());
    match (seconds, stream.channels, rate) {
        (Some(seconds), Some(channels @ 1..), Some(sample_rate @ 1..)) => Ok(AudioInfo {
            duration_ms: (seconds * 1000.0).round() as u32,
            channels,
            sample_rate,
        }),
        _ => Err(unsupported("길이나 채널 수, 표본율을 알 수 없습니다")),
    }
}

/// 영상의 길이와 크기, 1초의 장수를 읽는다.
pub fn probe_video(ffmpeg: &Path, file: &Path, format: &str, cancel: &Cancel) -> Result<VideoInfo> {
    let (stream, seconds) = ask(
        ffmpeg,
        (file, format),
        ("v:0", "width,height,avg_frame_rate,color_space"),
        cancel,
    )?;
    let stream = stream.ok_or_else(|| unsupported("영상이 들어 있지 않습니다"))?;
    let fps = stream.avg_frame_rate.and_then(|r| {
        let (up, down) = r.split_once('/')?;
        Some(up.parse::<f64>().ok()? / down.parse::<f64>().ok()?)
    });
    match (seconds, stream.width, stream.height, fps) {
        (Some(seconds), Some(width @ 1..), Some(height @ 1..), Some(fps))
            if fps.is_finite() && fps > 0.0 =>
        {
            Ok(VideoInfo {
                duration_ms: (seconds * 1000.0).round() as u32,
                width,
                height,
                fps,
                color: stream.color_space.filter(|c| c != "unknown"),
            })
        }
        _ => Err(unsupported("영상의 길이나 크기를 알 수 없습니다")),
    }
}

/// 영상에서 꺼낼 그림.
pub struct Pictures<'a> {
    /// 1초에 꺼낼 장수. 아래의 차례는 이 간격으로 센다.
    pub fps: f64,
    /// 긴 변을 이보다 크지 않게 줄인다.
    pub side: Option<u32>,
    /// 꺼낼 차례. 작은 것부터 적는다. 비어 있으면 모두 꺼낸다.
    pub only: &'a [u32],
}

/// 색이 세 바이트인 그림 하나.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// `dir`에 잠깐 쓴 뒤 읽는다. 같은 입력과 같은 FFmpeg로는 언제나 같은 그림이 나온다.
pub fn pictures(
    ffmpeg: &Path,
    (file, format): (&Path, &str),
    info: &VideoInfo,
    want: &Pictures<'_>,
    dir: &Path,
    cancel: &Cancel,
) -> Result<Vec<Picture>> {
    let mut input = OsString::from("file:");
    input.push(file);
    let mut filter = format!("fps={:.6}", want.fps);
    if !want.only.is_empty() {
        let each: Vec<_> = want.only.iter().map(|i| format!("eq(n,{i})")).collect();
        filter += &format!(",select='{}'", each.join("+"));
    }
    let size = match want.side {
        Some(side) => format!(
            "w='min(iw,{side})':h='min(ih,{side})':force_original_aspect_ratio=decrease:flags=area"
        ),
        None => "flags=accurate_rnd+full_chroma_int".into(),
    };
    filter += &format!(",scale={size}");
    // 색의 규격이 적히지 않은 HD 영상은 재생기처럼 BT.709로 읽는다. FFmpeg는 언제나 BT.601로 읽는다.
    if info.color.is_none() && info.width.max(info.height) >= 1280 {
        filter += ":in_color_matrix=bt709";
    }
    let args = [
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        demuxer(format),
        "-i",
    ]
    .map(OsStr::new);
    let rest = [
        "-map",
        "0:v:0",
        "-vf",
        &filter,
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-c:v",
        "ppm",
        "-f",
        "image2pipe",
        "-y",
        "frames.ppm",
    ]
    .map(OsStr::new);
    let args: Vec<_> = args
        .into_iter()
        .chain([input.as_os_str()])
        .chain(rest)
        .collect();
    run(&Run {
        exe: ffmpeg,
        args: &args,
        dir,
        limit: Duration::from_secs(600),
        cancel,
        tick: &|| {},
    })
    .map_err(blame)?;
    let bytes = fs::read(dir.join("frames.ppm"))?;
    split(&bytes).ok_or_else(|| {
        AppError::new(ErrorCode::ToolFailed).with_detail("FFmpeg가 만든 그림을 읽을 수 없습니다")
    })
}

/// 이어 붙은 PPM(P6)을 나눈다.
fn split(mut bytes: &[u8]) -> Option<Vec<Picture>> {
    let mut all = vec![];
    while !bytes.is_empty() {
        let mut words = bytes.splitn(5, |b| b.is_ascii_whitespace());
        let mut word = || std::str::from_utf8(words.next()?).ok();
        if word()? != "P6" {
            return None;
        }
        let (width, height) = (word()?.parse::<u32>().ok()?, word()?.parse::<u32>().ok()?);
        if word()? != "255" {
            return None;
        }
        let body = words.next()?;
        let len = width as usize * height as usize * 3;
        all.push(Picture {
            width,
            height,
            rgb: body.get(..len)?.to_vec(),
        });
        bytes = &body[len..];
    }
    (!all.is_empty()).then_some(all)
}

/// `file`을 OGG로 바꾼다. `dir`에 원본의 사본과 결과를 쓴다. 채널 수와 표본율은 원본을 따르고, 표지
/// 그림은 버린다. 같은 입력과 같은 FFmpeg로는 언제나 같은 파일이 나온다.
pub fn to_ogg(
    ffmpeg: &Path,
    file: &[u8],
    format: &str,
    quality: u8,
    dir: &Path,
    max: u64,
    cancel: &Cancel,
) -> Result<Ogg> {
    let [input, output] = ["in", "out.ogg"].map(|n| dir.join(n));
    fs::write(&input, file)?;
    let from = probe(ffmpeg, &input, format, cancel)?;
    let quality = quality.to_string();
    let args = [
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        demuxer(format),
        "-i",
        "in",
        "-map",
        "0:a:0",
        "-c:a",
        "libvorbis",
        "-q:a",
        &quality,
        "-fflags",
        "+bitexact",
        "-flags:a",
        "+bitexact",
        "-f",
        "ogg",
        "-y",
        "out.ogg",
    ]
    .map(OsStr::new);
    run(&Run {
        exe: ffmpeg,
        args: &args,
        dir,
        limit: Duration::from_secs(600),
        cancel,
        tick: &|| {},
    })
    .map_err(blame)?;
    let failed = |why: String| AppError::new(ErrorCode::ToolFailed).with_detail(why);
    let size = fs::metadata(&output).map(|m| m.len());
    if size.map_err(|_| failed("FFmpeg가 OGG를 만들지 않았습니다".into()))? > max {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail("out.ogg"));
    }
    let to = probe(ffmpeg, &output, "ogg", cancel)?;
    if (to.channels, to.sample_rate) != (from.channels, from.sample_rate) {
        return Err(failed(format!(
            "채널 수나 표본율이 달라졌습니다: {}채널 {}Hz → {}채널 {}Hz",
            from.channels, from.sample_rate, to.channels, to.sample_rate
        )));
    }
    Ok(Ogg {
        bytes: fs::read(output)?,
        from,
        to,
    })
}

/// 만든 파일과, 원본과 결과에 적힌 정보.
#[derive(Debug)]
pub struct Ogg {
    pub bytes: Vec<u8>,
    pub from: AudioInfo,
    pub to: AudioInfo,
}

/// 시험용 실행 파일을 FFmpeg의 이름으로 `dir`에 놓는다.
#[cfg(any(test, feature = "mock"))]
pub fn fake(tool: &Path, dir: &Path) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).expect("폴더");
    let [ffmpeg, ffprobe] = ["ffmpeg.exe", "ffprobe.exe"].map(|n| dir.join(n));
    std::fs::copy(tool, &ffmpeg).expect("ffmpeg");
    std::fs::copy(tool, ffprobe).expect("ffprobe");
    ffmpeg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::tests::fake as tool;
    use std::fs;
    use studio_core::{ErrorCode, ToolKind};

    const MAX: u64 = 1 << 20;

    fn info(duration_ms: u32, channels: u32, sample_rate: u32) -> AudioInfo {
        AudioInfo {
            duration_ms,
            channels,
            sample_rate,
        }
    }

    #[test]
    fn tc_m16_03_reads_what_the_file_says_or_why_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake(&tool(), &dir.path().join("bin"));
        let file = dir.path().join("0");
        let read = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            probe(&exe, &file, "wav", &Cancel::default())
        };
        assert_eq!(read(b"RIFF").unwrap(), info(500, 1, 22_050));
        assert_eq!(
            read(b"broken").unwrap_err().code,
            ErrorCode::FileTruncated,
            "프로그램 탓이 아니다"
        );
        let locked = read(b"drms").unwrap_err();
        assert_eq!(locked.code, ErrorCode::FormatUnsupported);
        assert!(locked.detail.unwrap().contains("DRM"));
    }

    #[test]
    fn tc_m16_04_makes_ogg_and_reports_both_lengths() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake(&tool(), &dir.path().join("bin"));
        let make =
            |bytes: &[u8], max| to_ogg(&exe, bytes, "wav", 5, dir.path(), max, &Cancel::default());
        let made = make(b"RIFF", MAX).unwrap();
        assert!(made.bytes.starts_with(b"OggS"));
        assert_eq!(
            (made.from, made.to),
            (info(500, 1, 22_050), info(500, 1, 22_050))
        );
        assert_eq!(make(b"RIFF cut", MAX).unwrap().to.duration_ms, 300);
        assert_eq!(
            make(b"RIFF", 10).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
    }

    /// 실제 FFmpeg로 세 형식을 바꾼다. 실행: `STUDIO_FFMPEG`에 ffmpeg.exe의 경로를 적고
    /// `cargo test -p studio-adapters real_ffmpeg -- --ignored`.
    #[test]
    #[ignore = "FFmpeg가 깔린 PC에서만 실행한다"]
    fn real_ffmpeg_converts_every_format() {
        let exe = std::env::var_os("STUDIO_FFMPEG").expect("STUDIO_FFMPEG이 필요합니다");
        let exe = Path::new(&exe);
        println!("{}", crate::tool::probe(ToolKind::Ffmpeg, exe).unwrap());
        for (name, format, said) in [
            ("tone.wav", "wav", info(500, 1, 22_050)),
            ("tone.mp3", "mp3", info(1200, 2, 44_100)),
            ("tone.m4a", "m4a", info(1200, 2, 48_000)),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = Path::new("../../tests/fixtures/audio").join(name);
            let path = fs::canonicalize(path).unwrap();
            let bytes = fs::read(&path).unwrap();
            let none = Cancel::default();
            assert_eq!(probe(exe, &path, format, &none).unwrap(), said, "{name}");
            let make =
                |quality| to_ogg(exe, &bytes, format, quality, dir.path(), MAX, &none).unwrap();
            let made = make(5);
            assert_eq!(made.from, said, "{name}");
            assert_eq!(
                (made.to.channels, made.to.sample_rate),
                (said.channels, said.sample_rate),
                "{name}"
            );
            assert!(
                made.to.duration_ms.abs_diff(said.duration_ms) < 100,
                "{name}"
            );
            assert_eq!(made.bytes, make(5).bytes, "{name}: 다시 만들어도 같다");
            assert!(make(9).bytes.len() > make(0).bytes.len(), "{name}");
            // 뒤가 잘린 MP3는 길이가 달라지고, 나머지는 읽지 못한다.
            let cut = &bytes[..bytes.len() / 2];
            let cut = to_ogg(exe, cut, format, 5, dir.path(), MAX, &none);
            match format {
                "m4a" => assert_eq!(cut.unwrap_err().code, ErrorCode::FileTruncated),
                "mp3" => assert!(cut.unwrap().to.duration_ms < 900),
                _ => assert!(cut.unwrap().to.duration_ms < 400),
            }
        }
    }
}
