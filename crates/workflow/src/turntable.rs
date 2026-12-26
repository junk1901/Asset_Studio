//! 대상을 빙 돌려 찍은 영상에서 방향별 그림을 골라 묶음으로 만든다.

use std::{
    fs,
    path::Path,
    sync::{Mutex, PoisonError},
};

use studio_adapters::{
    ffmpeg::{self, Picture, Pictures},
    tool,
};
use studio_core::{
    AppError, Cancel, Category, ErrorCode, JobOutput, MediaKind, Recipe, ReferencePlace, Result,
    Revision, ToolKind, TurnPick, Turntable, VideoInfo, new_id,
    recipe::{Op, VideoFrame},
};
use studio_processing::{Rgba, RgbaImage, encode_png, turntable as calc};
use studio_storage::{Library, Source, asset, reference, revision};

use crate::{Item, scheduler::Amounts, sheet};

/// 살펴볼 그림의 최대 장수. 한 바퀴면 1.5도마다 한 장이다.
const MOST: f64 = 240.0;
/// 받는 영상의 길이(ms)와 긴 변.
const LONGEST_MS: u32 = 60_000;
const LARGEST: u32 = 4096;
/// 살펴볼 때와 미리 볼 때의 크기.
const SIDE: u32 = 320;
const TILE: u32 = 160;
const COLUMNS: u32 = 16;

pub fn readable(format: &str) -> bool {
    ["mp4", "webm"].contains(&format)
}

/// 파일 저장소에 함께 적을 정보. 크기를 `width`에 적으면 그림으로 다루게 된다.
pub fn media(video: &VideoInfo) -> asset::MediaMeta {
    asset::MediaMeta {
        kind: MediaKind::Video,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1, "video": video }),
    }
}

/// 읽을 수 있는 영상인지 확인한다.
pub fn check(file: &Revision) -> Result<()> {
    if readable(&file.format) {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
        "{}: MP4, MOV, WebM 영상이 아닙니다",
        file.file_name
    )))
}

/// 꺼낸 그림을 펴 놓는 데 필요한 메모리.
pub fn need(lib: &Library, revision_id: &str, count: usize) -> Amounts {
    let size = lib.read(|c| revision::get(c, revision_id));
    let (w, h) = size
        .ok()
        .and_then(|r| r.video)
        .map_or((LARGEST, LARGEST), |v| (v.width, v.height));
    // 파일로 받은 것과 나눈 것, PNG로 바꿀 것을 잠깐 함께 들고 있는다.
    Amounts::memory(u64::from(w) * u64::from(h) * 10 * count as u64)
}

fn fits(video: &VideoInfo) -> Result<()> {
    if video.duration_ms <= LONGEST_MS && video.width.max(video.height) <= LARGEST {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::LimitExceeded).with_detail(
        "60초보다 길거나 4096픽셀보다 큰 영상입니다. 한 바퀴 도는 부분만 잘라 다시 가져와 주세요",
    ))
}

/// 살펴볼 때와 꺼낼 때가 같은 그림을 가리키도록 언제나 같은 간격으로 센다.
fn pace(video: &VideoInfo) -> f64 {
    video
        .fps
        .min(MOST * 1000.0 / f64::from(video.duration_ms.max(1)))
}

fn pictures(
    lib: &Library,
    exe: &Path,
    file: &Revision,
    (side, only): (Option<u32>, &[u32]),
    cancel: &Cancel,
) -> Result<(f64, Vec<Picture>)> {
    let from = (&*lib.blob_path(&file.hash)?, &*file.format);
    let video = ffmpeg::probe_video(exe, from.0, from.1, cancel)?;
    fits(&video)?;
    let fps = pace(&video);
    let want = Pictures { fps, side, only };
    let dir = lib.root().join("work").join(new_id());
    fs::create_dir_all(&dir)?;
    let made = ffmpeg::pictures(exe, from, &video, &want, &dir, cancel);
    let _ = fs::remove_dir_all(&dir);
    Ok((fps, made?))
}

/// 영상의 그림마다 본 방향과 쓸 수 있는지를 짐작한다. 모든 그림을 작게 늘어놓은 미리보기도 함께 준다.
/// `sheet`는 부르는 쪽이 채운다.
pub fn read(
    lib: &Library,
    revision_id: &str,
    exe: &Path,
    cancel: &Cancel,
) -> Result<(Turntable, RgbaImage)> {
    // 그림을 수백 장 편다. 한 번에 하나만 살펴본다.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);

    let file = lib.read(|c| revision::get(c, revision_id))?;
    check(&file)?;
    let (_, pictures) = pictures(lib, exe, &file, (Some(SIDE), &[]), cancel)?;
    let images = pictures
        .into_iter()
        .map(|p| calc::image(p.width, p.height, p.rgb))
        .collect::<Result<Vec<_>>>()?;
    let (frames, loops) = calc::read(&images)?;
    let (sheet, tile) = calc::contact(&images, TILE, COLUMNS);
    let read = Turntable {
        frames,
        loops,
        sheet: String::new(),
        columns: COLUMNS,
        tile,
    };
    Ok((read, sheet))
}

/// 여덟 방향의 이름. 화면의 `SIDE`와 같다.
const SIDES: [&str; 8] = [
    "앞",
    "앞 왼쪽",
    "왼쪽",
    "뒤 왼쪽",
    "뒤",
    "뒤 오른쪽",
    "오른쪽",
    "앞 오른쪽",
];

fn side(azimuth_deg: f64) -> Result<&'static str> {
    let at = azimuth_deg / 45.0;
    match at.fract() == 0.0 && (0.0..8.0).contains(&at) {
        true => Ok(SIDES[at as usize]),
        false => Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("방향은 0도부터 45도 간격으로 고릅니다")),
    }
}

/// 고른 그림을 원래 크기로 꺼내 새 에셋으로 만들고 방향별로 묶는다. 하나라도 안 되면 아무것도 남기지 않는다.
pub fn split(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    picks: &[TurnPick],
    exe: &Path,
    item: &Item,
) -> Result<Vec<String>> {
    let attempt = item
        .attempt
        .as_ref()
        .ok_or_else(|| AppError::new(ErrorCode::Internal).with_detail("작업 기록이 없습니다"))?;
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    if picks.is_empty() || picks.len() > SIDES.len() {
        return bad("한 방향에 그림 하나씩, 여덟 개까지 고를 수 있습니다");
    }
    let names = picks
        .iter()
        .map(|p| side(p.azimuth_deg))
        .collect::<Result<Vec<_>>>()?;
    let version = tool::probe(ToolKind::Ffmpeg, exe)?;
    let file = lib.read(|c| revision::get(c, revision_id))?;
    check(&file)?;
    let mut only: Vec<u32> = picks.iter().map(|p| p.frame).collect();
    only.sort_unstable();
    only.dedup();
    let (fps, pictures) = pictures(lib, exe, &file, (None, &only), &item.cancel)?;
    if pictures.len() != only.len() {
        return bad("영상에 없는 그림을 골랐습니다. 영상을 다시 살펴봐 주세요");
    }
    let mut files = vec![];
    for p in pictures {
        item.cancel.check()?;
        let image = calc::image(p.width, p.height, p.rgb)?;
        let image = RgbaImage::from_fn(image.width(), image.height(), |x, y| {
            let [r, g, b] = image.get_pixel(x, y).0;
            Rgba([r, g, b, 255])
        });
        files.push((encode_png(&image)?, sheet::media(&image, false, false)));
    }
    let sources: Vec<_> = files.iter().map(|f| Source::Bytes(&f.0)).collect();
    let staged = lib.stage(item.job_id.as_deref(), &sources, &item.cancel)?;
    item.wait_turn()?;
    staged.commit(&vec!["png"; files.len()], |tx, saved| {
        for (file, (_, media)) in saved.iter().zip(&files) {
            asset::insert_media(tx, &file.hash, media)?;
        }
        let title = asset::label(tx, &file.asset_id)?.0;
        let (mut ids, mut places) = (vec![], vec![]);
        for (pick, name) in picks.iter().zip(&names) {
            let at = only.iter().position(|f| *f == pick.frame).unwrap_or(0);
            let frame = VideoFrame {
                fps,
                frame: pick.frame,
                version: version.clone(),
            };
            let recipe = Recipe::single("frame", Op::VideoFrame(frame), None);
            let file_name = format!("{title} {name}.png");
            let id = asset::insert_derived(
                tx,
                project_id,
                Category::Reference,
                &file_name,
                |asset_id| {
                    let new = revision::NewDerived {
                        asset_id,
                        parent_id: None,
                        inputs: &[revision_id],
                        recipe: &recipe,
                        node_run_id: &attempt.node_id,
                        file_name: &file_name,
                        hash: &saved[at].hash,
                        sheet: None,
                        mask: None,
                    };
                    revision::insert_derived(tx, &new)
                },
            )?;
            places.push(ReferencePlace {
                azimuth_deg: pick.azimuth_deg,
                revision_id: id.clone(),
            });
            ids.push(id);
        }
        reference::save(tx, None, project_id, &title, &places)?;
        let output = JobOutput::Revision {
            revision_id: ids[0].clone(),
            asset_id: Some(revision::get(tx, &ids[0])?.asset_id),
        };
        item.succeed(tx, &output)?;
        Ok(ids)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{import::import_file, testing::Env};
    use studio_core::{ImportOptions, SourceOrigin, TurnVerdict};
    use studio_storage::license;

    /// 7.5도씩 돈 인형 48장에 흐린 그림(20번)과 되풀이된 그림(31번)을 심은 1초짜리 영상.
    const VIDEO: &[u8] = include_bytes!("../../../tests/fixtures/video/turn.mp4");

    fn fake(env: &Env) -> std::path::PathBuf {
        let tool = crate::testing::fake_tool();
        ffmpeg::fake(&tool, &env.dir.path().join("bin"))
    }

    /// 심은 것을 빼고 센 방향.
    fn truth(i: usize) -> f64 {
        (i - usize::from(i >= 31)) as f64 * 7.5
    }

    fn look(env: &Env, exe: &Path) -> String {
        let (_, id) = env.import("회전.mp4", VIDEO, Env::source(SourceOrigin::SelfMade));
        let (turn, sheet) = read(&env.lib, &id, exe, &Cancel::default()).unwrap();
        assert!(turn.loops);
        assert_eq!(turn.frames.len(), 49);
        assert_eq!(turn.tile, (TILE, TILE));
        assert_eq!(sheet.dimensions(), (TILE * COLUMNS, TILE * 4));
        for (i, f) in turn.frames.iter().enumerate() {
            let miss = (f.azimuth_deg - truth(i)).rem_euclid(360.0);
            assert!(miss.min(360.0 - miss) <= 5.0, "{i}번 {miss}");
            let verdict = match i {
                20 => TurnVerdict::Blurred,
                31 => TurnVerdict::Duplicate,
                _ => TurnVerdict::Good,
            };
            assert_eq!(f.verdict, verdict, "{i}번");
        }
        id
    }

    fn picks(of: &[(u32, f64)]) -> Vec<TurnPick> {
        let one = |&(frame, azimuth_deg): &(u32, f64)| TurnPick { frame, azimuth_deg };
        of.iter().map(one).collect()
    }

    #[test]
    fn tc_m02_09_a_turning_video_becomes_a_set_of_views() {
        let env = Env::new();
        let exe = fake(&env);
        let id = look(&env, &exe);
        // 얼굴 색이 앞에서는 보이고 뒤에서는 보이지 않는다.
        let of = [(0, 0.0), (12, 90.0), (24, 180.0), (37, 270.0)];
        let made = split(&env.lib, &env.project, &id, &picks(&of), &exe, &env.item()).unwrap();
        let sets = env.lib.read(|c| reference::list(c, &env.project)).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].name, "회전");
        let views: Vec<_> = sets[0]
            .views
            .iter()
            .map(|v| (v.azimuth_deg, &*v.name, &v.revision_id, v.width))
            .collect();
        let names = ["회전 앞", "회전 왼쪽", "회전 뒤", "회전 오른쪽"];
        for (i, view) in views.iter().enumerate() {
            assert_eq!(*view, (of[i].1, names[i], &made[i], 128));
        }
        let skin = |id: &str| {
            let image = crate::pipeline::load_image(&env.lib, id).unwrap();
            let is = |p: &&Rgba<u8>| p.0[0] > 200 && p.0[0].saturating_sub(p.0[2]) > 40;
            image
                .enumerate_pixels()
                .filter(|(_, y, p)| *y < 50 && is(p))
                .count()
        };
        assert!(skin(&made[0]) > 5 * skin(&made[2]).max(1));
        let r = env.lib.read(|c| revision::get(c, &made[1])).unwrap();
        let Op::VideoFrame(p) = &r.recipe.unwrap().nodes[0].op else {
            panic!()
        };
        assert_eq!((p.fps, p.frame), (24.0, 12));
        // 영상의 출처를 따른다.
        let source = env.lib.read(|c| license::source(c, &r.asset_id)).unwrap();
        assert_eq!(source.origin, SourceOrigin::Derived);
        assert_eq!(env.count("asset"), 5);
    }

    #[test]
    fn wrong_choices_leave_nothing_behind() {
        let env = Env::new();
        let exe = fake(&env);
        let (_, id) = env.import("회전.mp4", VIDEO, Env::source(SourceOrigin::SelfMade));
        let (_, other) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        for (id, of) in [
            (&id, &[][..]),
            (&id, &[(0, 30.0)]),
            (&id, &[(0, 0.0), (5, 0.0)]),
            (&id, &[(0, 0.0), (900, 90.0)]),
            (&other, &[(0, 0.0)]),
        ] {
            let made = split(&env.lib, &env.project, id, &picks(of), &exe, &env.item());
            assert_eq!(made.unwrap_err().code, ErrorCode::InvalidInput, "{of:?}");
        }
        assert_eq!(env.count("asset"), 2);
        assert_eq!(env.count("reference_set"), 0);
        let left = fs::read_dir(env.lib.root().join("work")).unwrap().count();
        assert_eq!(left, 0);
    }

    #[test]
    fn only_short_enough_videos_are_read_and_long_ones_are_sampled_wider() {
        let video = |duration_ms, width| VideoInfo {
            duration_ms,
            width,
            height: 100,
            fps: 30.0,
            color: None,
        };
        assert!(fits(&video(60_000, 4096)).is_ok());
        for bad in [video(60_001, 100), video(1000, 4097)] {
            assert_eq!(fits(&bad).unwrap_err().code, ErrorCode::LimitExceeded);
        }
        assert_eq!(pace(&video(5_000, 100)), 30.0);
        assert_eq!(pace(&video(60_000, 100)), 4.0);
    }

    #[test]
    fn a_video_is_kept_without_ffmpeg_and_read_once_it_is_there() {
        let env = Env::new();
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Reference,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: false,
        };
        let unit = env.file("회전.mp4", VIDEO).into();
        let bring = |exe| import_file(&env.lib, &unit, &options, exe, &Item::default()).unwrap();
        let first = bring(None);
        assert_eq!(first.error.unwrap().code, ErrorCode::ToolMissing);
        let asset_id = first.asset_id.unwrap();
        let video = || {
            env.lib.read(|c| revision::list(c, &asset_id)).unwrap()[0]
                .video
                .clone()
        };
        assert_eq!(video(), None);
        bring(Some(&fake(&env)));
        let video = video().unwrap();
        assert_eq!((video.width, video.height, video.fps), (128, 128, 24.0));
    }

    /// 실행: `STUDIO_FFMPEG`에 ffmpeg.exe의 경로를 적고
    /// `cargo test -p studio-workflow real_ffmpeg -- --ignored`.
    #[test]
    #[ignore = "FFmpeg가 깔린 PC에서만 실행한다"]
    fn real_ffmpeg_reads_a_turning_video() {
        let exe = std::env::var_os("STUDIO_FFMPEG").expect("STUDIO_FFMPEG이 필요합니다");
        let exe = Path::new(&exe);
        let env = Env::new();
        let id = look(&env, exe);
        let one = picks(&[(12, 90.0)]);
        let make = || split(&env.lib, &env.project, &id, &one, exe, &env.item()).unwrap();
        let hash = |id: &str| env.lib.read(|c| revision::get(c, id)).unwrap().hash;
        assert_eq!(hash(&make()[0]), hash(&make()[0]), "다시 꺼내도 같다");
    }
}
