use std::{
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use studio_core::{AppError, ErrorCode, Result};

use crate::migrate::{MIGRATIONS, migrate, version};

const CATALOG: &str = "catalog.db";
const FOLDERS: [&str; 6] = ["blobs", "staging", "work", "thumbs", "logs", "backups"];

/// 열려 있는 라이브러리. 값이 살아 있는 동안 다른 프로세스는 열 수 없다.
#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    // ponytail: 연결 하나를 읽기와 쓰기가 함께 쓴다. 목록 조회가 쓰기를 기다리게 되면 읽기 연결을 나눈다.
    db: Mutex<Connection>,
    /// `blobs/`로 옮기는 동안 잡는다. 내용이 같은 파일 둘이 서로 덮어쓰지 않게 한다.
    pub(crate) moving: Mutex<()>,
    #[cfg(test)]
    pub(crate) crash: Mutex<Option<crate::blob::Step>>,
    _lock: File,
}

impl Library {
    /// 새 라이브러리를 만든다. 이미 라이브러리면 그대로 열고, 다른 파일이 있는 폴더는 거부한다.
    pub fn create(root: &Path) -> Result<Self> {
        if !root.join(CATALOG).is_file() {
            // 여는 동안 `work`와 `staging`을 비우므로 사용자의 폴더가 있으면 안 된다. 만들다가 중단된 곳에서
            // 데이터베이스보다 먼저 생기는 것은 잠금 파일뿐이다.
            if root.exists()
                && fs::read_dir(root)?
                    .flatten()
                    .any(|e| e.file_name() != "library.lock")
            {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail("라이브러리는 빈 폴더에 만들어야 합니다"));
            }
            fs::create_dir_all(root)?;
        }
        Self::open_at(root)
    }

    pub fn open(root: &Path) -> Result<Self> {
        if !root.join(CATALOG).is_file() {
            return Err(AppError::new(ErrorCode::LibraryNotFound).with_detail(root.display()));
        }
        Self::open_at(root)
    }

    fn open_at(root: &Path) -> Result<Self> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("library.lock"))?;
        lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => AppError::new(ErrorCode::LibraryLocked),
            TryLockError::Error(e) => e.into(),
        })?;

        // SQLite는 260자를 넘는 경로를 스스로 다루지 못한다. `\\?\` 형식의 경로와 긴 경로용 VFS를 쓴다.
        let full = fs::canonicalize(root)?;
        let mut db = Connection::open_with_flags_and_vfs(
            full.join(CATALOG),
            OpenFlags::default(),
            "win32-longpath",
        )?;
        // 더 새로운 버전이면 파일을 전혀 바꾸지 않고 끝내야 하므로 가장 먼저 확인한다.
        if version(&db)? > MIGRATIONS.len() {
            return Err(ErrorCode::LibraryTooNew.into());
        }
        for folder in FOLDERS {
            fs::create_dir_all(root.join(folder))?;
        }
        db.busy_timeout(Duration::from_secs(5))?;
        // 전원이 나가도 커밋한 내용이 남도록 synchronous는 FULL로 둔다.
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;",
        )?;
        migrate(&mut db, &full, MIGRATIONS)?;
        let lib = Self {
            root: root.to_owned(),
            db: Mutex::new(db),
            moving: Mutex::default(),
            #[cfg(test)]
            crash: Mutex::new(None),
            _lock: lock,
        };
        lib.recover()?;
        Ok(lib)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 읽기. 안에서 `read`나 `write`를 다시 부르면 멈추므로 받은 연결만 쓴다.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        f(&*self.lock_db()?)
    }

    /// 한 트랜잭션으로 쓴다. `f`가 오류를 돌려주면 모두 취소한다.
    pub fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut db = self.lock_db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    fn lock_db(&self) -> Result<MutexGuard<'_, Connection>> {
        // 드라이브가 분리되면 알아볼 수 없는 SQLite 오류 대신 원인을 알린다.
        if !self.root.is_dir() {
            return Err(AppError::new(ErrorCode::LibraryNotFound).with_detail(self.root.display()));
        }
        // 트랜잭션은 panic 때 되돌려지므로 연결을 계속 써도 안전하다.
        Ok(self.db.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_m24_05_works_in_a_300_character_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = dir.path().to_owned();
        while root.to_string_lossy().chars().count() < 300 {
            root.push("한글 폴더 이름이 아주 깁니다");
        }
        drop(Library::create(&root).unwrap());
        let lib = Library::open(&root).unwrap();
        lib.write(|tx| crate::project::create(tx, "시험", ""))
            .unwrap();
        assert_eq!(lib.root(), root);
    }

    #[test]
    fn tc_m01_03_second_open_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("한글 라이브러리");
        let first = Library::create(&root).unwrap();
        assert_eq!(
            Library::open(&root).unwrap_err().code,
            ErrorCode::LibraryLocked
        );
        drop(first);
        Library::open(&root).unwrap();
    }

    #[test]
    fn open_reports_missing_library() {
        let dir = tempfile::tempdir().unwrap();
        let e = Library::open(&dir.path().join("없음")).unwrap_err();
        assert_eq!(e.code, ErrorCode::LibraryNotFound);
        assert!(!dir.path().join("없음").exists());
    }

    #[test]
    fn create_refuses_folder_with_other_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("내 문서.txt"), "x").unwrap();
        let e = Library::create(dir.path()).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn create_never_touches_folders_that_look_like_ours() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["work", "staging"] {
            let file = dir.path().join(name).join("내 문서.txt");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "x").unwrap();
            let e = Library::create(dir.path()).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput);
            assert!(file.exists());
            fs::remove_dir_all(file.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn create_finishes_what_was_interrupted() {
        // 잠금 파일만 만들었을 때와 빈 데이터베이스까지 만들었을 때.
        for files in [&["library.lock"][..], &["library.lock", CATALOG]] {
            let dir = tempfile::tempdir().unwrap();
            for name in files {
                fs::write(dir.path().join(name), "").unwrap();
            }
            Library::create(dir.path()).unwrap();
        }
    }

    #[test]
    fn failed_write_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let r: Result<()> = lib.write(|tx| {
            tx.execute("INSERT INTO tag(name) VALUES ('a')", [])?;
            Err(ErrorCode::Cancelled.into())
        });
        assert_eq!(r.unwrap_err().code, ErrorCode::Cancelled);
        let n: i64 = lib
            .read(|c| Ok(c.query_row("SELECT count(*) FROM tag", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let r = lib.write(|tx| {
            Ok(tx.execute(
                "INSERT INTO asset_tag(asset_id, tag_id) VALUES ('x', 1)",
                [],
            )?)
        });
        assert!(r.is_err());
    }
}
