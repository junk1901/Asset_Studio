//! 고른 파일, 폴더, ZIP에서 가져올 것을 찾고, 함께 써야 하는 파일끼리 묶는다.
//!
//! ZIP은 어디에도 풀지 않고 필요한 파일만 라이브러리로 바로 읽는다. 그래서 ZIP에 적힌 경로로
//! 파일이 만들어지는 일이 없다.

use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use studio_core::{AppError, ErrorCode, Result};
use studio_processing::{Limits, links};
use studio_storage::Open;
use zip::{ZipArchive, read::ZipFileEntry, result::ZipError};

const MAX_FILES: usize = 10_000;
const MAX_TOTAL: u64 = 8 << 30;
const MAX_RATIO: u64 = 200;
/// 이보다 작게 풀리는 파일은 압축비를 보지 않는다. 빈 그림이나 글은 원래 잘 줄어든다.
const RATIO_FROM: u64 = 4 << 20;

/// 묶음에 든 파일 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// 묶음 안의 상대 경로. `/`로 구분한다.
    pub name: String,
    /// 디스크의 파일. ZIP 안의 파일이면 그 ZIP이다.
    pub path: PathBuf,
    /// ZIP 안에서의 순서와 이름.
    pub entry: Option<(usize, String)>,
}

/// 에셋 하나가 될 파일들.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Unit {
    /// 화면에 보여 줄 이름.
    pub label: String,
    pub main: Part,
    /// 주 파일이 가리키는 파일.
    pub with: Vec<Part>,
    /// 주 파일이 가리키지만 고른 범위에 없는 파일.
    pub missing: Vec<String>,
    /// 폴더나 ZIP을 열지 못한 이유. 있으면 가져오지 않는다.
    pub problem: Option<AppError>,
}

/// 묶음이 생기기 전에 저장된 작업에는 경로만 있다.
#[derive(Deserialize)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)] // 읽는 동안에만 쓴다.
enum Saved {
    Path(PathBuf),
    Unit {
        label: String,
        main: Part,
        with: Vec<Part>,
        missing: Vec<String>,
        problem: Option<AppError>,
    },
}

impl From<Saved> for Unit {
    fn from(saved: Saved) -> Self {
        match saved {
            Saved::Path(path) => path.into(),
            Saved::Unit {
                label,
                main,
                with,
                missing,
                problem,
            } => Self {
                label,
                main,
                with,
                missing,
                problem,
            },
        }
    }
}

impl From<PathBuf> for Unit {
    fn from(path: PathBuf) -> Self {
        let main = Part::file(path);
        Self {
            label: main.name.clone(),
            main,
            with: vec![],
            missing: vec![],
            problem: None,
        }
    }
}

impl Unit {
    /// 주 파일이 먼저다.
    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        std::iter::once(&self.main).chain(&self.with)
    }
}

impl Part {
    fn file(path: PathBuf) -> Self {
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self {
            name: name.to_string_lossy().into_owned(),
            path,
            entry: None,
        }
    }

    pub fn file_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or_default()
    }

    /// 원래 있던 곳.
    pub fn origin(&self) -> String {
        let path = self.path.to_string_lossy();
        match &self.entry {
            Some((_, name)) => format!("{path}/{name}"),
            None => path.into_owned(),
        }
    }

    pub(crate) fn ext(&self) -> String {
        let name = self.file_name();
        name.rsplit_once('.')
            .map_or(String::new(), |(_, ext)| ext.to_ascii_lowercase())
    }

    /// 풀었을 때의 크기.
    pub fn size(&self) -> Result<u64> {
        let Some((index, _)) = self.entry else {
            return Ok(fs::metadata(&self.path)?.len());
        };
        let zip = open(&self.path)?;
        Ok(zip.by_index_data(index).map_err(zip_error)?.size())
    }

    /// 가져와도 되는 파일인가. ZIP 안의 파일은 열 때 확인한다.
    pub fn check(&self, limits: &Limits) -> Result<()> {
        if self.entry.is_some() {
            return Ok(());
        }
        let meta = fs::metadata(&self.path)?;
        if !meta.is_file() {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail("파일이 아닙니다"));
        }
        check_size(meta.len(), limits)?;
        Ok(File::open(&self.path).map(drop)?)
    }

    /// 앞에서부터 `len`바이트까지만 읽는다.
    pub fn head(&self, len: u64) -> Result<Vec<u8>> {
        let mut out = vec![];
        self.open(&mut |r| {
            r.take(len).read_to_end(&mut out)?;
            Ok(())
        })?;
        Ok(out)
    }
}

impl Open for Part {
    /// ZIP 안의 파일은 적힌 크기까지만 읽는다.
    fn open(&self, read: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()> {
        let Some((index, name)) = &self.entry else {
            return read(&mut File::open(&self.path)?);
        };
        // ponytail: 파일마다 ZIP의 목록을 다시 읽는다. 수천 개짜리 ZIP이 느리면 목록을 나눠 쓴다.
        let mut zip = open(&self.path)?;
        let (found, size) = {
            let entry = zip.by_index_data(*index).map_err(zip_error)?;
            check_entry(&entry)?;
            (entry_name(entry.name_raw())?, entry.size())
        };
        if found != *name {
            return Err(AppError::new(ErrorCode::InvalidState)
                .with_detail("고른 뒤에 ZIP이 바뀌었습니다. 다시 골라 주세요"));
        }
        let mut entry = Entry {
            from: zip.by_index(*index).map_err(zip_error)?,
            left: size,
            broken: None,
        };
        let result = read(&mut entry);
        entry.broken.map_or(result, Err)
    }
}

/// ZIP 안의 파일. 읽다가 생긴 문제를 디스크에 쓰다가 생긴 문제와 구분한다.
struct Entry<R> {
    from: R,
    left: u64,
    broken: Option<AppError>,
}

impl<R: Read> Read for Entry<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let problem = match self.from.read(buf) {
            Ok(n) if n as u64 <= self.left => {
                self.left -= n as u64;
                return Ok(n);
            }
            Ok(_) => AppError::new(ErrorCode::ArchiveUnsafe)
                .with_detail("적힌 크기보다 큰 파일이 들어 있습니다"),
            Err(e) => AppError::new(ErrorCode::FileTruncated).with_detail(e),
        };
        self.broken = Some(problem);
        Err(io::ErrorKind::InvalidData.into())
    }
}

fn open(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
    ZipArchive::new(BufReader::new(File::open(path)?)).map_err(zip_error)
}

fn zip_error(e: ZipError) -> AppError {
    match e {
        ZipError::Io(e) if e.kind() != io::ErrorKind::UnexpectedEof => e.into(),
        ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_) => {
            AppError::new(ErrorCode::FormatUnsupported).with_detail(e)
        }
        _ => AppError::new(ErrorCode::FileTruncated).with_detail(e),
    }
}

/// ZIP에 적힌 이름. 밖을 가리키면 거부한다.
fn entry_name(raw: &[u8]) -> Result<String> {
    // 한국어 Windows는 이름을 CP949로 적고, 요즘 도구는 UTF-8로 적는다.
    let name = match std::str::from_utf8(raw) {
        Ok(name) => name.to_owned(),
        Err(_) => encoding_rs::EUC_KR
            .decode_without_bom_handling(raw)
            .0
            .into_owned(),
    };
    resolve("", &name).ok_or_else(|| {
        AppError::new(ErrorCode::ArchiveUnsafe).with_detail(format!("바깥을 가리키는 이름: {name}"))
    })
}

fn check_entry(e: &ZipFileEntry<'_>) -> Result<()> {
    let unsafe_zip = |why: String| Err(AppError::new(ErrorCode::ArchiveUnsafe).with_detail(why));
    let (size, packed) = (e.size(), e.compressed_size());
    if e.is_symlink() {
        return unsafe_zip("다른 곳을 가리키는 링크가 들어 있습니다".into());
    }
    if e.encrypted() {
        return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail("암호가 걸린 ZIP"));
    }
    if size > RATIO_FROM && size / MAX_RATIO > packed {
        return unsafe_zip(format!("{packed}바이트가 {size}바이트로 풀립니다"));
    }
    check_size(size, &Limits::default())
}

/// `folder`에서 본 상대 경로를 묶음 안의 경로로 바꾼다. 밖을 가리키면 `None`이다.
fn resolve(folder: &str, link: &str) -> Option<String> {
    let link = link.replace('\\', "/");
    if link.starts_with('/') || link.contains([':', '\0']) {
        return None;
    }
    let mut out: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            name => out.push(name),
        }
    }
    Some(out.join("/"))
}

/// `main`에 적힌 `link`가 `names`의 몇 번째인가. Windows처럼 대소문자를 가리지 않는다.
pub(crate) fn linked<'a>(
    main: &str,
    link: &str,
    mut names: impl Iterator<Item = &'a str>,
) -> Option<usize> {
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let want = resolve(folder, link)?.to_lowercase();
    names.position(|name| name.to_lowercase() == want)
}

/// 이름만 같은 것이 하나뿐이면 그것. 만든 사람의 PC 경로가 적힌 FBX에서 쓴다.
pub(crate) fn same_name<'a>(link: &str, names: impl Iterator<Item = &'a str>) -> Option<usize> {
    let last = |s: &str| s.rsplit(['/', '\\']).next().map(str::to_lowercase);
    let want = last(link);
    let mut same = names.enumerate().filter(|(_, name)| last(name) == want);
    let (at, _) = same.next()?;
    same.next().is_none().then_some(at)
}

/// 운영체제가 만든 파일과 숨긴 파일.
fn junk(name: &str) -> bool {
    name.split('/').any(|n| {
        n.starts_with('.')
            || ["__MACOSX", "Thumbs.db", "desktop.ini"]
                .iter()
                .any(|j| j.eq_ignore_ascii_case(n))
    })
}

fn too_many(count: usize) -> AppError {
    AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
        "파일이 {count}개입니다. 한 번에 {MAX_FILES}개까지 됩니다"
    ))
}

/// ZIP에 든 파일. 하나라도 위험하면 전체를 거부한다.
fn in_zip(path: &Path) -> Result<Vec<Part>> {
    let zip = open(path)?;
    if zip.len() > MAX_FILES {
        return Err(too_many(zip.len()));
    }
    let (mut out, mut total) = (vec![], 0_u64);
    for index in 0..zip.len() {
        let entry = zip.by_index_data(index).map_err(zip_error)?;
        let name = entry_name(entry.name_raw())?;
        check_entry(&entry)?;
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL {
            return Err(AppError::new(ErrorCode::ArchiveUnsafe)
                .with_detail(format!("풀면 {}GB가 넘습니다", MAX_TOTAL >> 30)));
        }
        if !entry.is_dir() && !junk(&name) {
            out.push(Part {
                name: name.clone(),
                path: path.to_owned(),
                entry: Some((index, name)),
            });
        }
    }
    Ok(out)
}

/// 폴더에 든 파일. 바로 가기 폴더와 링크는 따라가지 않는다.
fn in_folder(root: &Path) -> Result<Vec<Part>> {
    let (mut out, mut folders) = (vec![], vec![(root.to_owned(), String::new())]);
    while let Some((folder, prefix)) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type()?;
            if junk(&name) || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                folders.push((entry.path(), format!("{name}/")));
            } else {
                out.push(Part {
                    name,
                    path: entry.path(),
                    entry: None,
                });
            }
            if out.len() + folders.len() > MAX_FILES {
                return Err(too_many(out.len() + folders.len()));
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// 고른 것들에서 가져올 것을 찾는다. 열지 못한 폴더나 ZIP도 이유와 함께 하나로 센다.
pub fn scan(paths: Vec<PathBuf>) -> Vec<Unit> {
    let mut out = vec![];
    // 낱개로 고른 파일은 같은 폴더에서 고른 것끼리만 묶는다.
    let mut loose: Vec<(PathBuf, Vec<Part>)> = vec![];
    for path in paths {
        let part = Part::file(path.clone());
        let is_zip = part.ext() == "zip";
        if !is_zip && !path.is_dir() {
            let folder = path.parent().map(Path::to_owned).unwrap_or_default();
            match loose.iter_mut().find(|(f, _)| *f == folder) {
                Some((_, parts)) => parts.push(part),
                None => loose.push((folder, vec![part])),
            }
            continue;
        }
        let found = if is_zip {
            in_zip(&path)
        } else {
            in_folder(&path)
        };
        let label = part.name;
        let problem = match found {
            Ok(parts) if parts.is_empty() => {
                AppError::new(ErrorCode::FileEmpty).with_detail("가져올 파일이 없습니다")
            }
            Ok(parts) => {
                out.extend(group(parts, &format!("{label}/")));
                continue;
            }
            Err(e) => e,
        };
        out.push(Unit {
            problem: Some(problem),
            ..path.into()
        });
    }
    for (_, parts) in loose {
        out.extend(group(parts, ""));
    }
    out
}

/// 가리키는 파일끼리 묶는다. 모든 파일이 적어도 한 묶음에 들어간다.
fn group(parts: Vec<Part>, prefix: &str) -> Vec<Unit> {
    let by_name: HashMap<_, _> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.to_lowercase(), i))
        .collect();
    let (mut to, mut missing) = (vec![], vec![]);
    for part in &parts {
        let (mut found, mut lost) = (vec![], vec![]);
        let folder = part.name.rsplit_once('/').map_or("", |(f, _)| f);
        for link in links_of(part) {
            let at = resolve(folder, &link).and_then(|n| by_name.get(&n.to_lowercase()));
            match at {
                Some(i) => found.push(*i),
                None => lost.push(link),
            }
        }
        if ["png", "webp", "jpg", "jpeg", "gif", "bmp"].contains(&&*part.ext()) {
            let stem = part.name.rsplit_once('.').map_or("", |(s, _)| s);
            let same = ["json", "xml"].map(|ext| format!("{stem}.{ext}").to_lowercase());
            found.extend(same.iter().filter_map(|n| by_name.get(n)));
        }
        to.push(found);
        missing.push(lost);
    }
    let used: BTreeSet<_> = to
        .iter()
        .enumerate()
        .flat_map(|(from, list)| list.iter().filter(move |i| **i != from))
        .copied()
        .collect();
    let mut placed = vec![false; parts.len()];
    let mut out = vec![];
    // 서로를 가리키는 파일들은 주 파일이 없으므로 나중에 남은 것부터 주 파일로 삼는다.
    let first = (0..parts.len()).filter(|i| !used.contains(i));
    for start in first.chain(0..parts.len()).collect::<Vec<_>>() {
        if placed[start] {
            continue;
        }
        let (mut members, mut at) = (vec![start], 0);
        while let Some(i) = members.get(at) {
            placed[*i] = true;
            let more: Vec<_> = to[*i]
                .iter()
                .filter(|m| !members.contains(m))
                .copied()
                .collect();
            for m in more {
                if !members.contains(&m) {
                    members.push(m);
                }
            }
            at += 1;
        }
        out.push(unit(&parts, &members, &missing, prefix));
    }
    out
}

fn links_of(part: &Part) -> Vec<String> {
    let ext = part.ext();
    let Some(len) = links::bytes_to_read(&ext) else {
        return vec![];
    };
    // 읽지 못한 이유는 가져올 때 다시 읽으며 알린다.
    part.head(len).map_or(vec![], |b| links::links(&ext, &b))
}

fn unit(parts: &[Part], members: &[usize], missing: &[Vec<String>], prefix: &str) -> Unit {
    // 함께 쓰는 파일들이 모두 들어 있는 가장 가까운 폴더부터의 경로로 줄인다.
    let folder = |i: &usize| -> Vec<&str> {
        let mut all: Vec<_> = parts[*i].name.split('/').collect();
        all.pop();
        all
    };
    let mut shared = folder(&members[0]);
    for other in members.iter().map(folder) {
        let same = shared
            .iter()
            .zip(&other)
            .take_while(|(a, b)| a == b)
            .count();
        shared.truncate(same);
    }
    let cut = shared.iter().map(|s| s.len() + 1).sum::<usize>();
    let mut list = members.iter().map(|i| Part {
        name: parts[*i].name[cut..].to_owned(),
        ..parts[*i].clone()
    });
    let main = list.next().unwrap_or_else(|| parts[members[0]].clone());
    let with: Vec<_> = list.collect();
    let label = format!("{prefix}{}", parts[members[0]].name);
    let lost: BTreeSet<_> = members.iter().flat_map(|i| missing[*i].clone()).collect();
    Unit {
        label: match with.len() {
            0 => label,
            n => format!("{label} 외 {n}개"),
        },
        main,
        with,
        missing: lost.into_iter().collect(),
        problem: None,
    }
}

/// 파일 하나의 크기가 허용 범위인가.
fn check_size(size: u64, limits: &Limits) -> Result<()> {
    if size > limits.max_file_bytes {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
            "{size}바이트, 허용 {}바이트",
            limits.max_file_bytes
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    /// 이름과 내용으로 만든 ZIP.
    pub(crate) fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(vec![]));
        for (name, bytes) in files {
            z.start_file(*name, SimpleFileOptions::default()).unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    const TMX: &[u8] = br#"<map><tileset firstgid="1" source="../tiles/town.tsx"/></map>"#;
    const TSX: &[u8] = br#"<tileset><image source="img/town.png"/></tileset>"#;
    const GLTF: &[u8] =
        br#"{"images":[{"uri":"tex/a%20b.png"},{"uri":"C:/x.png"},{"uri":"../../x.png"}]}"#;

    /// 지도 묶음, 모델 묶음, 시트와 그 정보, 그림 하나.
    pub(crate) const PACK: &[(&str, &[u8])] = &[
        ("game/maps/town.tmx", TMX),
        ("game/tiles/town.tsx", TSX),
        ("game/tiles/img/Town.PNG", b"1"),
        ("model/ball.gltf", GLTF),
        ("model/tex/a b.png", b"2"),
        ("sheet/run.png", b"3"),
        ("sheet/run.json", b"{}"),
        ("solo.png", b"4"),
        (".git/config", b"5"),
        ("__MACOSX/solo.png", b"6"),
    ];

    fn names(u: &Unit) -> (String, Vec<&str>) {
        let with = u.with.iter().map(|p| p.name.as_str()).collect();
        (format!("{} = {}", u.label, u.main.name), with)
    }

    fn check(units: &[Unit], root: &str) {
        let got: Vec<_> = units.iter().map(names).collect();
        let want = [
            (
                "game/maps/town.tmx 외 2개 = maps/town.tmx",
                vec!["tiles/town.tsx", "tiles/img/Town.PNG"],
            ),
            ("model/ball.gltf 외 1개 = ball.gltf", vec!["tex/a b.png"]),
            ("sheet/run.png 외 1개 = run.png", vec!["run.json"]),
            ("solo.png = solo.png", vec![]),
        ];
        let want: Vec<_> = want
            .into_iter()
            .map(|(a, b)| (format!("{root}/{a}"), b))
            .collect();
        assert_eq!(got, want);
        assert_eq!(
            units[1].missing,
            ["../../x.png", "C:/x.png"],
            "묶음 밖은 읽지 않는다"
        );
        assert_eq!(units[0].with[1].head(9).unwrap(), b"1");
    }

    #[test]
    fn tc_m02_06_folders_and_zips_keep_related_files_together() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("팩");
        for (name, bytes) in PACK {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        check(&scan(vec![root]), "팩");
        let file = dir.path().join("팩.zip");
        fs::write(&file, zip(PACK)).unwrap();
        check(&scan(vec![file]), "팩.zip");
    }

    #[test]
    fn loose_files_are_grouped_only_with_what_was_picked() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        let (map, tiles) = (
            put("a.tmx", b"<map><tileset source='b.tsx'/></map>"),
            put("b.tsx", b"<tileset/>"),
        );
        let alone = scan(vec![map.clone()]);
        assert_eq!(
            (alone[0].with.len(), &alone[0].missing[..]),
            (0, &["b.tsx".to_owned()][..])
        );
        let both = scan(vec![tiles, map]);
        assert_eq!((both.len(), both[0].main.name.as_str()), (1, "a.tmx"));
        // 폴더 안의 링크는 따라가지 않는다.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([dir.path().join("sub"), std::env::temp_dir()])
            .output()
            .unwrap();
        assert!(made.status.success());
        assert_eq!(in_folder(dir.path()).unwrap().len(), 2);
        // 서로를 가리켜도 사라지지 않는다.
        let ring = [
            put("c.tsx", b"<tileset source='d.tsx'/>"),
            put("d.tsx", b"<tileset source='c.tsx'/>"),
        ];
        let ring = scan(ring.to_vec());
        assert_eq!((ring.len(), ring[0].with.len()), (1, 1));
    }

    #[test]
    fn korean_names_from_windows_are_read() {
        let mut bytes = zip(&[("????.png", b"x")]);
        // CP949로 적은 "투수"
        let name = [0xC5, 0xF5, 0xBC, 0xF6];
        while let Some(at) = bytes.windows(4).position(|w| w == b"????") {
            bytes[at..at + 4].copy_from_slice(&name);
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.zip");
        fs::write(&file, bytes).unwrap();
        let units = scan(vec![file]);
        assert_eq!(units[0].main.name, "투수.png");
        assert_eq!(units[0].main.head(5).unwrap(), b"x");
    }

    #[test]
    fn tc_m02_07_dangerous_zips_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("in");
        fs::create_dir(&inside).unwrap();
        let try_zip = |name: &str, bytes: Vec<u8>| {
            let file = inside.join(name);
            fs::write(&file, bytes).unwrap();
            let mut units = scan(vec![file]);
            assert_eq!(units.len(), 1, "{name}");
            units.remove(0)
        };
        let code = |u: &Unit| u.problem.as_ref().map(|e| e.code);
        let refused = Some(ErrorCode::ArchiveUnsafe);
        for name in [
            "../a.png",
            "x/../../a.png",
            "/a.png",
            "C:/a.png",
            "C:a.png",
            "..\\a.png",
            "\\\\pc\\a.png",
        ] {
            assert_eq!(
                code(&try_zip("탈출.zip", zip(&[("ok.png", b"1"), (name, b"2")]))),
                refused,
                "{name}"
            );
        }
        let mut z = ZipWriter::new(Cursor::new(vec![]));
        z.add_symlink("a.png", "../../secret", SimpleFileOptions::default())
            .unwrap();
        assert_eq!(
            code(&try_zip("링크.zip", z.finish().unwrap().into_inner())),
            refused
        );
        let zeros = vec![0; RATIO_FROM as usize * 2];
        assert_eq!(
            code(&try_zip("폭탄.zip", zip(&[("a.png", &zeros)]))),
            refused
        );
        let mut z = ZipWriter::new(Cursor::new(vec![]));
        for i in 0..=MAX_FILES {
            z.start_file(
                format!("{i}"),
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        }
        let many = try_zip("많음.zip", z.finish().unwrap().into_inner());
        assert_eq!(code(&many), Some(ErrorCode::LimitExceeded));

        // 크기를 실제보다 작게 적은 ZIP은 목록만 봐서는 알 수 없고, 읽을 때 멈춘다.
        let mut lying = zip(&[("a.png", &[7; 5000])]);
        while let Some(at) = lying.windows(4).position(|w| w == 5000_u32.to_le_bytes()) {
            lying[at..at + 4].copy_from_slice(&10_u32.to_le_bytes());
        }
        let unit = try_zip("거짓.zip", lying);
        assert!(unit.main.head(1 << 20).is_err());

        let whole = zip(&[("a.png", &[7; 5000])]);
        let cut = try_zip("절단.zip", whole[..whole.len() / 2].to_vec());
        assert_eq!(code(&cut), Some(ErrorCode::FileTruncated));
        assert_eq!(
            code(&try_zip("빈.zip", zip(&[]))),
            Some(ErrorCode::FileEmpty)
        );
        // 바깥에 아무것도 생기지 않았다.
        let outside: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(outside.len(), 1);
    }

    #[test]
    fn jobs_saved_before_bundles_can_still_run() {
        let unit: Unit = serde_json::from_str(r#""C:/그림/투수.png""#).unwrap();
        assert_eq!(
            (unit.label.as_str(), unit.main.entry.is_none()),
            ("투수.png", true)
        );
        let json = serde_json::to_string(&unit).unwrap();
        assert_eq!(serde_json::from_str::<Unit>(&json).unwrap(), unit);
    }
}
