//! 내용 해시로 찾는 파일 저장소.
//!
//! `stage`(복사·해시·재확인) → `commit`(이동·DB 기록) 순서로만 파일이 등록된다. 어느 지점에서
//! 중단되어도 DB에는 완성된 에셋만 있고, 다음에 열 때 `recover`가 남은 임시 파일을 지운다.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::PoisonError,
};

use rusqlite::{Transaction, params};
use studio_core::{AppError, Cancel, ErrorCode, Result, new_id, now_ms};

use crate::Library;

pub enum Source<'a> {
    File(&'a Path),
    Bytes(&'a [u8]),
    Open(&'a dyn Open),
}

/// 디스크의 파일이 아닌 곳(예: ZIP 안)에서 읽는 내용.
pub trait Open {
    fn open(&self, read: &mut dyn FnMut(&mut dyn Read) -> Result<()>) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub hash: String,
    pub size: u64,
}

/// 라이브러리 안으로 복사했지만 아직 등록하지 않은 파일. 버리면 바로 지운다.
#[derive(Debug)]
pub struct Staged<'a> {
    lib: &'a Library,
    journal_id: String,
    files: Vec<Stored>,
    keep: bool,
}

/// 테스트가 강제 종료를 흉내 내는 지점.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Staged,
    Hashed,
    Moved,
    Recorded,
}

impl Library {
    /// 파일을 staging으로 복사하면서 해시하고, 디스크에서 다시 읽어 같은지 확인한다.
    pub fn stage(
        &self,
        job_id: Option<&str>,
        sources: &[Source<'_>],
        cancel: &Cancel,
    ) -> Result<Staged<'_>> {
        let journal_id = new_id();
        self.write(|tx| {
            tx.execute(
                "INSERT INTO import_journal(id, job_id, phase, files_json, created_at)
                 VALUES (?1, ?2, 'staging', '[]', ?3)",
                params![journal_id, job_id, now_ms()],
            )?;
            Ok(())
        })?;
        let mut staged = Staged {
            lib: self,
            journal_id,
            files: vec![],
            keep: false,
        };
        fs::create_dir_all(staged.dir())?;
        for source in sources {
            staged.copy(source, cancel)?;
        }
        staged.hashed()?;
        self.crash_point(Step::Hashed, &mut staged)?;
        Ok(staged)
    }

    /// 해시에 해당하는 파일 위치. 해시 형식이 아니면 거부하므로 경로 탈출이 생기지 않는다.
    pub fn blob_path(&self, hash: &str) -> Result<PathBuf> {
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail("해시 형식이 아닙니다"));
        }
        Ok(self
            .root()
            .join("blobs")
            .join(&hash[..2])
            .join(&hash[2..4])
            .join(hash))
    }

    /// 파일 전체를 읽고 내용이 해시와 같은지 확인한다.
    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>> {
        let bytes = fs::read(self.blob_path(hash)?).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => AppError::new(ErrorCode::BlobMissing).with_detail(hash),
            _ => e.into(),
        })?;
        if blake3::hash(&bytes).to_hex().as_str() != hash {
            return Err(AppError::new(ErrorCode::BlobCorrupt).with_detail(hash));
        }
        Ok(bytes)
    }

    /// 지난 실행이 남긴 staging 파일과 저널을 지운다. 잠금을 잡은 상태에서만 부른다.
    pub(crate) fn recover(&self) -> Result<()> {
        for entry in fs::read_dir(self.root().join("staging"))? {
            fs::remove_dir_all(entry?.path())?;
        }
        self.write(|tx| {
            tx.execute("DELETE FROM import_journal", [])?;
            Ok(())
        })
    }

    #[cfg(test)]
    pub(crate) fn crash_at(&self, step: Step) {
        *self.crash.lock().unwrap() = Some(step);
    }

    #[cfg(test)]
    fn crash_point(&self, step: Step, staged: &mut Staged<'_>) -> Result<()> {
        if *self.crash.lock().unwrap() == Some(step) {
            staged.keep = true;
            return Err(AppError::new(ErrorCode::Internal).with_detail("시험용 중단"));
        }
        Ok(())
    }

    #[cfg(not(test))]
    #[inline]
    fn crash_point(&self, _: Step, _: &mut Staged<'_>) -> Result<()> {
        Ok(())
    }
}

impl Staged<'_> {
    fn dir(&self) -> PathBuf {
        self.lib.root().join("staging").join(&self.journal_id)
    }

    /// 등록 전에 내용을 검사할 때 쓰는 위치.
    pub fn path(&self, index: usize) -> PathBuf {
        self.dir().join(index.to_string())
    }

    /// 복사한 파일을 검사해 만든 내용을 함께 등록하도록 더한다.
    pub fn add(&mut self, bytes: &[u8]) -> Result<()> {
        self.copy(&Source::Bytes(bytes), &Cancel::default())?;
        self.hashed()
    }

    fn copy(&mut self, source: &Source<'_>, cancel: &Cancel) -> Result<()> {
        let path = self.path(self.files.len());
        let written = match source {
            Source::File(p) => copy_hashed(&mut File::open(p)?, &path, cancel)?,
            Source::Bytes(b) => copy_hashed(&mut &b[..], &path, cancel)?,
            Source::Open(o) => {
                let mut written = None;
                o.open(&mut |r| {
                    written = Some(copy_hashed(r, &path, cancel)?);
                    Ok(())
                })?;
                written.ok_or_else(|| AppError::new(ErrorCode::Internal))?
            }
        };
        let lib = self.lib;
        lib.crash_point(Step::Staged, self)?;
        if hash_file(&path, cancel)? != written.hash {
            return Err(AppError::new(ErrorCode::BlobCorrupt)
                .with_detail("복사한 파일을 다시 읽으니 내용이 다릅니다"));
        }
        self.files.push(written);
        Ok(())
    }

    fn hashed(&self) -> Result<()> {
        let hashes: Vec<_> = self.files.iter().map(|f| &f.hash).collect();
        self.lib.write(|tx| {
            tx.execute(
                "UPDATE import_journal SET phase = 'hashed', files_json = ?2 WHERE id = ?1",
                params![self.journal_id, serde_json::to_string(&hashes)?],
            )?;
            Ok(())
        })
    }

    pub fn files(&self) -> &[Stored] {
        &self.files
    }

    /// 파일을 `blobs/`로 옮기고, `record`가 쓰는 행과 blob 행을 한 트랜잭션으로 기록한다.
    pub fn commit<T>(
        mut self,
        formats: &[&str],
        record: impl FnOnce(&Transaction<'_>, &[Stored]) -> Result<T>,
    ) -> Result<T> {
        assert_eq!(
            formats.len(),
            self.files.len(),
            "파일마다 형식이 하나씩 필요하다"
        );
        let mut moved = HashSet::new();
        for (i, file) in self.files.iter().enumerate() {
            if moved.insert(&file.hash) {
                self.move_to_blobs(&self.path(i), &file.hash)?;
            }
        }
        let lib = self.lib;
        lib.crash_point(Step::Moved, &mut self)?;
        lib.write(|tx| {
            for (file, format) in self.files.iter().zip(formats) {
                tx.execute(
                    "INSERT INTO blob(hash, size, format, created_at, verified_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)
                     ON CONFLICT(hash) DO UPDATE SET verified_at = excluded.verified_at",
                    params![file.hash, file.size as i64, format, now_ms()],
                )?;
            }
            let value = record(tx, &self.files)?;
            tx.execute(
                "DELETE FROM import_journal WHERE id = ?1",
                [&self.journal_id],
            )?;
            lib.crash_point(Step::Recorded, &mut self)?;
            Ok(value)
        })
    }

    fn move_to_blobs(&self, from: &Path, hash: &str) -> Result<()> {
        let _one = self
            .lib
            .moving
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let to = self.lib.blob_path(hash)?;
        if to.is_file() {
            if hash_file(&to, &Cancel::default())? == hash {
                return Ok(());
            }
            // 손상된 사본은 방금 확인한 정상 파일로 바꾼다.
            remove_readonly(&to)?;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(from, &to)?;
        let mut permissions = fs::metadata(&to)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&to, permissions)?;
        Ok(())
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        // 여기서 실패해도 다음에 열 때 recover가 다시 지운다.
        let _ = fs::remove_dir_all(self.dir());
        let _ = self.lib.write(|tx| {
            tx.execute(
                "DELETE FROM import_journal WHERE id = ?1",
                [&self.journal_id],
            )?;
            Ok(())
        });
    }
}

#[allow(clippy::permissions_set_readonly_false)] // Windows 전용 앱이다.
fn remove_readonly(path: &Path) -> Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(false);
    Ok(fs::set_permissions(path, permissions)?)
}

fn each_chunk(
    from: &mut dyn Read,
    cancel: &Cancel,
    mut f: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    let mut buffer = vec![0; 1 << 20];
    loop {
        cancel.check()?;
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => f(&buffer[..n])?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
}

fn copy_hashed(from: &mut dyn Read, to: &Path, cancel: &Cancel) -> Result<Stored> {
    let mut out = File::create_new(to)?;
    let (mut hasher, mut size) = (blake3::Hasher::new(), 0);
    each_chunk(from, cancel, |chunk| {
        hasher.update(chunk);
        size += chunk.len() as u64;
        out.write_all(chunk)
    })?;
    out.sync_all()?;
    Ok(Stored {
        hash: hasher.finalize().to_hex().to_string(),
        size,
    })
}

fn hash_file(path: &Path, cancel: &Cancel) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    each_chunk(&mut File::open(path)?, cancel, |chunk| {
        hasher.update(chunk);
        Ok(())
    })?;
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project;

    fn count(lib: &Library, table: &str) -> i64 {
        lib.read(|c| Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?))
            .unwrap()
    }

    fn staging_entries(lib: &Library) -> usize {
        fs::read_dir(lib.root().join("staging")).unwrap().count()
    }

    fn put(lib: &Library, bytes: &[u8]) -> Result<String> {
        lib.stage(None, &[Source::Bytes(bytes)], &Cancel::default())?
            .commit(&["bin"], |_, f| Ok(f[0].hash.clone()))
    }

    #[test]
    fn same_content_can_be_stored_at_the_same_time() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        for round in 0..40_u32 {
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        let staged = lib
                            .stage(
                                None,
                                &[Source::Bytes(&round.to_le_bytes())],
                                &Cancel::default(),
                            )
                            .unwrap();
                        start.wait();
                        staged.commit(&["bin"], |_, _| Ok(())).unwrap();
                    });
                }
            });
        }
        assert_eq!(count(&lib, "blob"), 40);
    }

    #[test]
    fn stores_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let src = dir
            .path()
            .parent()
            .unwrap()
            .join(format!("원화 {}.bin", studio_core::new_id()));
        fs::write(&src, b"hello").unwrap();
        let hash = lib
            .stage(None, &[Source::File(&src)], &Cancel::default())
            .unwrap()
            .commit(&["bin"], |_, f| Ok(f[0].hash.clone()))
            .unwrap();
        fs::remove_file(&src).unwrap();
        assert_eq!(hash, blake3::hash(b"hello").to_hex().as_str());
        assert_eq!(lib.read_blob(&hash).unwrap(), b"hello");
        assert_eq!(
            (staging_entries(&lib), count(&lib, "import_journal")),
            (0, 0)
        );
    }

    #[test]
    fn same_content_is_one_blob() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        assert_eq!(put(&lib, b"x").unwrap(), put(&lib, b"x").unwrap());
        assert_eq!(count(&lib, "blob"), 1);
        // 한 묶음 안에 같은 파일이 두 번 있어도 된다.
        lib.stage(
            None,
            &[Source::Bytes(b"y"), Source::Bytes(b"y")],
            &Cancel::default(),
        )
        .unwrap()
        .commit(&["bin", "bin"], |_, _| Ok(()))
        .unwrap();
        assert_eq!(count(&lib, "blob"), 2);
    }

    #[test]
    fn tc_m02_05_crash_at_any_step_leaves_no_partial_asset() {
        for step in [Step::Staged, Step::Hashed, Step::Moved, Step::Recorded] {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::create(dir.path()).unwrap();
            lib.crash_at(step);
            let r = lib
                .stage(
                    None,
                    &[Source::Bytes(b"a"), Source::Bytes(b"b")],
                    &Cancel::default(),
                )
                .and_then(|s| s.commit(&["bin", "bin"], |tx, _| project::create(tx, "에셋", "")));
            assert!(r.is_err(), "{step:?}");
            assert!(
                staging_entries(&lib) > 0,
                "{step:?}: 중단을 흉내 내지 못했다"
            );
            drop(lib);

            let lib = Library::open(dir.path()).unwrap();
            assert_eq!(count(&lib, "blob"), 0, "{step:?}");
            assert_eq!(count(&lib, "project"), 0, "{step:?}");
            assert_eq!(count(&lib, "import_journal"), 0, "{step:?}");
            assert_eq!(staging_entries(&lib), 0, "{step:?}");
            // 복구 뒤에는 같은 파일을 정상으로 다시 넣을 수 있다.
            put(&lib, b"a").unwrap();
            assert_eq!(count(&lib, "blob"), 1, "{step:?}");
        }
    }

    #[test]
    fn error_or_drop_cleans_up_immediately() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let cancel = Cancel::default();
        drop(lib.stage(None, &[Source::Bytes(b"a")], &cancel).unwrap());
        assert_eq!(
            (staging_entries(&lib), count(&lib, "import_journal")),
            (0, 0)
        );

        let missing = dir.path().join("없는 파일");
        let e = lib
            .stage(None, &[Source::File(&missing)], &cancel)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Io);
        cancel.cancel();
        let e = lib
            .stage(None, &[Source::Bytes(b"a")], &cancel)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Cancelled);
        assert_eq!(
            (staging_entries(&lib), count(&lib, "import_journal")),
            (0, 0)
        );
    }

    #[test]
    fn detects_missing_and_corrupt_blob_and_heals_on_reimport() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let hash = put(&lib, b"original").unwrap();
        let path = lib.blob_path(&hash).unwrap();
        assert!(fs::metadata(&path).unwrap().permissions().readonly());

        remove_readonly(&path).unwrap();
        fs::write(&path, b"broken").unwrap();
        assert_eq!(
            lib.read_blob(&hash).unwrap_err().code,
            ErrorCode::BlobCorrupt
        );
        put(&lib, b"original").unwrap();
        assert_eq!(lib.read_blob(&hash).unwrap(), b"original");

        remove_readonly(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(
            lib.read_blob(&hash).unwrap_err().code,
            ErrorCode::BlobMissing
        );
    }

    #[test]
    fn blob_path_accepts_only_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        for bad in [
            "",
            "..",
            "../../catalog.db",
            &"g".repeat(64),
            &"A".repeat(64),
        ] {
            assert_eq!(
                lib.blob_path(bad).unwrap_err().code,
                ErrorCode::InvalidInput,
                "{bad}"
            );
        }
    }
}
