//! 화면이 주소로 읽는 이미지, 소리, 3D 모델. 주소에는 리비전 ID와 크기만 오고, 파일 경로는 받지 않는다.

use std::{
    fs,
    io::Write,
    sync::{Mutex, PoisonError},
};

use studio_core::{AppError, ErrorCode, Result, new_id};
use studio_processing::{
    Limits, decode, encode_png,
    links::percent_decode,
    mesh,
    pixel::shrink_to_fit,
    probe::{format, mime},
};
use studio_storage::{Library, revision};

use crate::{
    bundle::{linked, same_name},
    pipeline::load_image,
};

/// 목록을 열면 수백 장을 한꺼번에 요청한다. 원본을 여러 장 동시에 풀면 메모리가 부족해지므로
/// 한 장씩 만든다. 이미 만든 것은 기다리지 않고 읽는다.
static MAKING: Mutex<()> = Mutex::new(());

const SIZES: [&str; 3] = ["128", "256", "512"];

#[derive(Debug)]
pub struct Served {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// `/<리비전 ID>`의 소리. 승인하기 전에 들어 볼 수 있게 한다.
pub fn sound(lib: &Library, path: &str) -> Result<Served> {
    let file = lib.read(|c| revision::get(c, path.trim_start_matches('/')))?;
    let mime = mime(&file.format)
        .filter(|m| m.starts_with("audio/") || m.starts_with("video/"))
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(path))?;
    Ok(Served {
        mime,
        bytes: lib.read_blob(&file.hash)?,
    })
}

/// `/<리비전 ID>/<함께 쓰는 파일>`. 이름을 비우면 모델 자체다.
pub fn model(lib: &Library, path: &str) -> Result<Served> {
    let unknown = || AppError::new(ErrorCode::NotFound).with_detail(path);
    let (id, link) = path
        .strip_prefix('/')
        .and_then(|p| p.split_once('/'))
        .ok_or_else(unknown)?;
    let file = lib.read(|c| revision::get(c, id))?;
    if !mesh::readable(&file.format) {
        return Err(unknown());
    }
    if link.is_empty() {
        return Ok(Served {
            mime: "application/octet-stream",
            bytes: lib.read_blob(&file.hash)?,
        });
    }
    let link = percent_decode(link);
    let with = lib.read(|c| revision::sidecars(c, id))?;
    let names = || with.iter().map(|(name, _)| name.as_str());
    let at = linked(&file.file_name, &link, names()).or_else(|| same_name(&link, names()));
    let (name, hash) = &with[at.ok_or_else(unknown)?];
    let bytes = lib.read_blob(hash)?;
    Ok(Served {
        mime: mime(&format(&bytes, name)).unwrap_or("application/octet-stream"),
        bytes,
    })
}

/// 재생기가 달라고 한 부분(`bytes=100-199`, `bytes=100-`). 답할 수 없는 요청이면 없다.
/// 이것이 없으면 중간으로 건너뛰지 못한다.
pub fn part(asked: &str, len: usize) -> Option<std::ops::Range<usize>> {
    let (from, to) = asked.strip_prefix("bytes=")?.split_once('-')?;
    let from = from.parse().ok()?;
    let to = match to {
        "" => len,
        to => to.parse::<usize>().ok()?.saturating_add(1).min(len),
    };
    (from < to).then_some(from..to)
}

/// 화면이 그린 3D 모델의 작은 그림을 맡아 둔다. 지워져도 화면이 다시 그린다.
pub fn keep_drawn(lib: &Library, id: &str, picture: &[u8]) -> Result<()> {
    let file = lib.read(|c| revision::get(c, id))?;
    if !mesh::readable(&file.format) {
        return Err(AppError::new(ErrorCode::NotFound).with_detail(id));
    }
    let image = decode(picture, &Limits::default())?.image;
    let png = encode_png(&shrink_to_fit(&image, 256))?;
    put(lib, &drawn(&file.id), &png)
}

/// 함께 둔 그림에 따라 모양이 달라져서, 파일 해시가 아니라 리비전마다 둔다.
fn drawn(id: &str) -> String {
    format!("{id}_model.png")
}

/// 쓰는 도중에 다른 요청이 읽지 않도록 완성한 파일을 이름만 바꿔 넣는다.
fn put(lib: &Library, name: &str, bytes: &[u8]) -> Result<()> {
    let folder = lib.root().join("thumbs");
    fs::create_dir_all(&folder)?;
    let temp = folder.join(new_id());
    fs::File::create_new(&temp)?.write_all(bytes)?;
    Ok(fs::rename(temp, folder.join(name))?)
}

/// `/<리비전 ID>/<크기>`의 이미지. 크기는 128, 256, 512, full 가운데 하나다. 3D 모델의 그림을 화면이
/// 아직 맡기지 않았으면 내용이 비어 있다.
pub fn image(lib: &Library, path: &str) -> Result<Served> {
    let unknown = || AppError::new(ErrorCode::NotFound).with_detail(path);
    let (id, size) = path
        .strip_prefix('/')
        .and_then(|p| p.split_once('/'))
        .ok_or_else(unknown)?;
    if size != "full" && !SIZES.contains(&size) {
        return Err(unknown());
    }
    let file = lib.read(|c| revision::get(c, id))?;
    if size == "full"
        && let Some(mime) = mime(&file.format).filter(|m| m.starts_with("image/"))
    {
        return Ok(Served {
            mime,
            bytes: lib.read_blob(&file.hash)?,
        });
    }
    let folder = lib.root().join("thumbs");
    if size != "full" && mesh::readable(&file.format) {
        return Ok(Served {
            mime: "image/png",
            bytes: fs::read(folder.join(drawn(&file.id))).unwrap_or_default(),
        });
    }
    if file.width.is_none() {
        return Err(unknown());
    }
    let name = format!("{}_{size}.png", file.hash);
    let cached = folder.join(&name);
    let bytes = match fs::read(&cached) {
        Ok(bytes) => bytes,
        Err(_) => {
            let _one = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
            if let Ok(bytes) = fs::read(&cached) {
                return Ok(Served {
                    mime: "image/png",
                    bytes,
                }); // 기다리는 동안 만들어졌다.
            }
            let image = load_image(lib, id)?;
            // 화면이 읽지 못하는 PSD, ASE, SVG는 원래 크기의 PNG로 바꿔 준다.
            let bytes = match size {
                "full" => encode_png(&image)?,
                _ => encode_png(&shrink_to_fit(&image, size.parse()?))?,
            };
            put(lib, &name, &bytes)?;
            bytes
        }
    };
    Ok(Served {
        mime: "image/png",
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use studio_core::SourceOrigin;
    use studio_processing::{Rgba, RgbaImage};

    #[test]
    fn parts_of_a_sound_can_be_asked_for() {
        assert_eq!(part("bytes=0-", 10), Some(0..10));
        assert_eq!(part("bytes=3-5", 10), Some(3..6));
        assert_eq!(part("bytes=3-99", 10), Some(3..10), "끝을 넘으면 끝까지");
        for bad in [
            "bytes=10-",
            "bytes=5-3",
            "bytes=-3",
            "bytes=0-1,4-5",
            "3-5",
            "",
        ] {
            assert_eq!(part(bad, 10), None, "{bad}");
        }
        assert_eq!(part("bytes=0-", 0), None);
    }

    #[test]
    fn a_model_is_served_with_only_the_files_kept_beside_it() {
        use crate::{Item, bundle, import::import_file};
        let env = Env::new();
        let obj = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let mtl = b"newmtl m\nmap_Kd ../tex/wood 1.png\n";
        let zip = env.file(
            "모델.zip",
            &bundle::tests::zip(&[
                ("모델/a.obj", obj),
                ("모델/a.mtl", mtl),
                ("tex/wood 1.png", &Env::picture(1)),
            ]),
        );
        let options = studio_core::ImportOptions {
            project_id: env.project.clone(),
            category: studio_core::Category::Prop,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: true,
        };
        let unit = bundle::scan(vec![zip]).remove(0);
        let done = import_file(&env.lib, &unit, &options, None, &Item::default()).unwrap();
        let asset = done.asset_id.unwrap();
        let id = &env.lib.read(|c| revision::list(c, &asset)).unwrap()[0].id;
        let get = |rest: &str| model(&env.lib, &format!("/{id}/{rest}"));

        assert_eq!(get("").unwrap().bytes, obj);
        assert_eq!(get("a.mtl").unwrap().bytes, mtl);
        let picture = get("..%2Ftex%2Fwood%201.png").unwrap();
        assert_eq!(
            (picture.mime, picture.bytes),
            ("image/png", Env::picture(1))
        );
        // FBX에는 만든 사람의 PC에 있던 경로가 적혀 있기도 하다. 이름이 같으면 그 파일로 본다.
        assert!(get("C%3A%5Cwork%5CWOOD%201.png").is_ok());
        for bad in ["b.png", "..%2F..%2Fa.obj", "%FF"] {
            assert_eq!(get(bad).unwrap_err().code, ErrorCode::NotFound, "{bad}");
        }
        let (_, picture) = env.import(
            "그림.png",
            &Env::picture(2),
            Env::source(SourceOrigin::SelfMade),
        );
        assert!(
            model(&env.lib, &format!("/{picture}/")).is_err(),
            "모델만 준다"
        );
    }

    fn size(bytes: &[u8]) -> (u32, u32) {
        decode(bytes, &Limits::default())
            .unwrap()
            .image
            .dimensions()
    }

    #[test]
    fn tc_m03_04_deleted_thumbnails_are_made_again() {
        let env = Env::new();
        let (_, id) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        let path = format!("/{id}/128");
        let first = image(&env.lib, &path).unwrap();
        assert_eq!((first.mime, size(&first.bytes)), ("image/png", (80, 128)));
        let folder = env.lib.root().join("thumbs");
        let cached = || fs::read_dir(&folder).unwrap().count();
        assert_eq!(cached(), 1);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(image(&env.lib, &path).unwrap().bytes, first.bytes);
        assert_eq!(cached(), 1);
    }

    /// 모델의 작은 그림은 화면이 그려 맡긴다. 맡기기 전에는 빈 내용을 주어 화면이 그리게 한다.
    #[test]
    fn a_model_shows_the_picture_the_screen_drew() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, id) = env.import(
            "로봇.glb",
            include_bytes!("../../../tests/fixtures/model/robot.glb"),
            mine(),
        );
        let get = |size: &str| image(&env.lib, &format!("/{id}/{size}"));
        assert!(get("256").unwrap().bytes.is_empty());
        // 화면 배율이 높으면 더 크게 그려 온다.
        let drawn = encode_png(&RgbaImage::from_pixel(384, 384, Rgba([1, 2, 3, 255]))).unwrap();
        keep_drawn(&env.lib, &id, &drawn).unwrap();
        for asked in ["128", "256"] {
            assert_eq!(size(&get(asked).unwrap().bytes), (256, 256));
        }
        assert!(get("full").is_err(), "모델 자체는 그림이 아니다");
        assert!(
            keep_drawn(&env.lib, &id, b"model").is_err(),
            "그림만 받는다"
        );
        let (_, picture) = env.import("그림.png", &Env::picture(2), mine());
        assert!(
            keep_drawn(&env.lib, &picture, &drawn).is_err(),
            "모델만 받는다"
        );
        fs::remove_dir_all(env.lib.root().join("thumbs")).unwrap();
        assert!(
            get("256").unwrap().bytes.is_empty(),
            "지우면 다시 그리게 한다"
        );
    }

    #[test]
    fn small_pictures_are_not_enlarged() {
        let env = Env::new();
        let png =
            studio_processing::encode_png(&RgbaImage::from_pixel(16, 9, Rgba([1, 2, 3, 255])))
                .unwrap();
        let (_, id) = env.import("작은.png", &png, Env::source(SourceOrigin::Unknown));
        assert_eq!(
            size(&image(&env.lib, &format!("/{id}/256")).unwrap().bytes),
            (16, 9)
        );
        assert_eq!(image(&env.lib, &format!("/{id}/full")).unwrap().bytes, png);
    }

    /// 화면은 이 형식들을 읽지 못하고, SVG는 바깥 파일을 가리킬 수 있다.
    #[test]
    fn layered_and_vector_files_are_shown_as_png() {
        let env = Env::new();
        for (name, bytes) in [
            (
                "a.psd",
                &include_bytes!("../../../tests/fixtures/layered/ball.psd")[..],
            ),
            (
                "a.aseprite",
                include_bytes!("../../../tests/fixtures/layered/slime.aseprite"),
            ),
            (
                "a.svg",
                include_bytes!("../../../tests/fixtures/layered/badge.svg"),
            ),
        ] {
            let (_, id) = env.import(name, bytes, Env::source(SourceOrigin::Unknown));
            let full = image(&env.lib, &format!("/{id}/full")).unwrap();
            assert_eq!(full.mime, "image/png", "{name}");
            assert!(full.bytes.starts_with(b"\x89PNG"), "{name}");
            let side = if name == "a.svg" { 24 } else { 64 };
            assert_eq!(size(&full.bytes), (side, side), "{name}");
        }
    }

    #[test]
    fn tc_m24_04_only_known_revisions_and_sizes_are_served() {
        let env = Env::new();
        let (_, id) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        let (_, text) = env.import("a.hex", b"ff0000\n", Env::source(SourceOrigin::Unknown));
        let hash = env.lib.read(|c| revision::get(c, &id)).unwrap().hash;
        for path in [
            "",
            "/",
            "/128",
            "/../catalog.db",
            "/..%2f..%2fcatalog.db/128",
            "/C:/Windows/win.ini",
            &format!("/{id}"),
            &format!("/{id}/129"),
            &format!("/{id}/128/x"),
            &format!("/{id}/../128"),
            &format!("/{hash}/128"),
            &format!("/{}/128", studio_core::new_id()),
            &format!("/{text}/full"),
        ] {
            assert!(image(&env.lib, path).is_err(), "{path}");
        }
    }
}
