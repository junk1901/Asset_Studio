//! 그림 한 장에서 깊이와 면의 방향을 짐작한다.

use studio_core::{
    AppError, Category, ErrorCode, Recipe, RenderLook, Result,
    recipe::{NormalFromDepth, Op},
};
use studio_processing::{RgbaImage, atlas, maps};
use studio_storage::{Library, revision};

use crate::{Item, matte::ModelFiles, pipeline, scheduler::Amounts, sheet};

/// 만든 그림은 게임에 쓸 결과가 아니라 참고 그림이라 새 에셋으로 둔다. 모델에서 그린 참고 그림과 같다.
pub fn estimate(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    look: RenderLook,
    files: &ModelFiles,
    item: &Item,
) -> Result<String> {
    if sheet::meta(lib, revision_id)?.is_some() {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("시트는 나누기 전의 그림에서 깊이를 뽑아 주세요"));
    }
    let recipe = Recipe::estimate(look, &files.name, &files.sha256)?;
    let image = pipeline::load_image(lib, revision_id)?;
    let (at, values) = maps::prepare(&image)?;
    let (w, h) = at.input;
    let raw = files.run([1, 3, h as usize, w as usize], values, item)?;
    let mut made = maps::depth(&image, &at, raw)?;
    let mut what = "깊이";
    if let Some(Op::NormalFromDepth(NormalFromDepth { strength })) =
        recipe.nodes.get(1).map(|n| &n.op)
    {
        made = maps::normal(&made, *strength);
        what = "표면 방향";
    }
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let shown = RgbaImage::from_fn(made.width(), made.height(), |x, y| {
        studio_processing::Rgba(made.get_pixel(x, y).0.map(|v| (v / 257) as u8))
    });
    let made = sheet::Made {
        image: &shown,
        // 8비트로 줄이면 층이 진다.
        exact: Some(atlas::encode_exact(&made)?),
        sheet: None,
        mask: None,
        file_name: &format!("{} {what}.png", sheet::stem(&from.file_name)),
    };
    sheet::save_as_asset(
        lib,
        project_id,
        Some(Category::Reference),
        (&[revision_id], &recipe),
        &made,
        &[],
        item,
    )
}

/// 모델이 쓰는 메모리는 그림의 크기와 거의 상관없다. 실제로 재서 정했다(phase3.md의 T3B-04).
pub fn need(lib: &Library, hash: &str) -> Amounts {
    let mut need = pipeline::need(lib, hash, []);
    need.memory = need.memory * 3 + (1 << 30);
    need.threads = u32::MAX;
    need
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Env, export_one, tiny};
    use studio_core::{SourceInfo, SourceOrigin};
    use studio_processing::{Rgba, encode_png};
    use studio_storage::asset;

    #[test]
    fn a_picture_gives_a_depth_and_a_direction_marked_as_a_guess() {
        let Some(files) = tiny() else {
            eprintln!("onnxruntime.dll이 없어 건너뜁니다");
            return;
        };
        let env = Env::new();
        // 시험 모델은 밝은 곳을 가깝다고 한다. 오른쪽으로 갈수록 밝다.
        let im = RgbaImage::from_fn(120, 90, |x, y| {
            let inside = (20..100).contains(&x) && (10..80).contains(&y);
            let v = (x * 2) as u8;
            Rgba([v, v, v, if inside { 255 } else { 0 }])
        });
        let png = encode_png(&im).unwrap();
        let mine = SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        };
        let (asset_id, original) = env.import("주인공.png", &png, mine);
        let make = |look| estimate(&env.lib, &env.project, &original, look, &files, &env.item());
        let read = |id: &str| {
            let r = env.lib.read(|c| revision::get(c, id)).unwrap();
            let exact = atlas::values(&env.lib.read_blob(&r.hash).unwrap()).unwrap();
            (r, exact)
        };

        let (r, depth) = read(&make(RenderLook::Depth).unwrap());
        assert_eq!(r.file_name, "주인공 깊이.png");
        assert_ne!(r.asset_id, asset_id, "원래 그림의 결과와 섞이지 않는다");
        let row = env.lib.read(|c| asset::detail(c, &r.asset_id)).unwrap().row;
        assert_eq!((row.category, &row.base_id), (Category::Reference, &r.id));
        assert_eq!(depth.dimensions(), (120, 90));
        let at = |x| depth.get_pixel(x, 45).0;
        assert!(at(22)[0] < 3000 && at(97)[0] > 62000);
        assert!((31000..34500).contains(&at(60)[0]), "{:?}", at(60));
        assert_eq!((at(5)[3], at(60)[3]), (0, 65535));
        // 8비트로 줄였다면 나올 수 없는 값이 있다.
        assert!(depth.pixels().any(|p| p.0[0] % 257 != 0));
        let nodes = r.recipe.unwrap().nodes;
        let [Op::DepthEstimate(p)] = &nodes.iter().map(|n| n.op.clone()).collect::<Vec<_>>()[..]
        else {
            panic!("{nodes:?}")
        };
        assert_eq!(p.sha256, files.sha256);

        // 내보내도 값이 그대로이고, 짐작한 것임을 알 수 있다.
        let (r, _) = read(&row.revision_id);
        let (entry, out) = export_one(&env, &r);
        let png = std::fs::read(out.join(entry["path"].as_str().unwrap())).unwrap();
        assert_eq!(png, env.lib.read_blob(&r.hash).unwrap());
        assert_eq!(entry["image"]["color_space"], "linear");
        let geometry = &entry["geometry"];
        assert_eq!(geometry["provenance"], "estimated");
        assert_eq!(geometry["look"], "depth");
        assert_eq!(geometry["depth_scale"], "relative");
        assert!(geometry.get("depth_m").is_none(), "실제 거리는 없다");

        let (r, normal) = read(&make(RenderLook::Normal).unwrap());
        assert_eq!(r.file_name, "주인공 표면 방향.png");
        assert_eq!(r.recipe.unwrap().nodes.len(), 2);
        let [x, y, z, _] = normal.get_pixel(60, 45).0;
        assert!(x < 31500 && y.abs_diff(32768) < 300 && z > 60000);

        for look in [RenderLook::Color, RenderLook::Clay] {
            assert_eq!(make(look).unwrap_err().code, ErrorCode::InvalidInput);
        }
    }

    /// 진짜 모델로 만든 깊이를 원래 절차(`transformers`의 전처리)로 만든 깊이와 견준다.
    /// `STUDIO_MODELS`는 두 파일을 받아 둔 폴더다.
    #[test]
    #[ignore = "모델 99MB가 필요하다"]
    fn tc_m05_09_depth_follows_the_reference_output() {
        let folder = std::env::var_os("STUDIO_MODELS").expect("STUDIO_MODELS");
        let files = ModelFiles::find(folder.as_ref(), studio_adapters::model::depth()).unwrap();
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/onnx");
        let png = std::fs::read(fixtures.join("figure.png")).unwrap();
        let want = std::fs::read(fixtures.join("figure-depth.png")).unwrap();
        let want = atlas::values(&want).unwrap();
        let env = Env::new();
        let (_, id) = env.import("인형.png", &png, Env::source(SourceOrigin::SelfMade));
        let look = RenderLook::Depth;
        let made = estimate(&env.lib, &env.project, &id, look, &files, &env.item()).unwrap();
        let made = env.lib.read(|c| revision::get(c, &made)).unwrap();
        let made = atlas::values(&env.lib.read_blob(&made.hash).unwrap()).unwrap();
        assert_eq!(made.dimensions(), want.dimensions());
        let pairs: Vec<_> = made
            .pixels()
            .zip(want.pixels())
            .filter(|(a, _)| a.0[3] > 0)
            .map(|(a, b)| (f64::from(a.0[0]), f64::from(b.0[0])))
            .collect();
        let n = pairs.len() as f64;
        let mean = |f: fn(&(f64, f64)) -> f64| pairs.iter().map(f).sum::<f64>() / n;
        let (ma, mb) = (mean(|p| p.0), mean(|p| p.1));
        let sum =
            |f: &dyn Fn(f64, f64) -> f64| pairs.iter().map(|(a, b)| f(a - ma, b - mb)).sum::<f64>();
        let r = sum(&|a, b| a * b) / (sum(&|a, _| a * a) * sum(&|_, b| b * b)).sqrt();
        eprintln!("상관계수 {r:.5}");
        assert!(r >= 0.99, "{r}");
    }
}
