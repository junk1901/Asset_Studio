//! 인터넷에서 받는 모델과 실행 라이브러리. 출처, 크기, 해시, 라이선스를 코드에 적어 두고,
//! 사용자가 승인한 해시의 파일만 받는다.

use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use sha2::{Digest, Sha256};
use studio_core::{AppError, Cancel, ErrorCode, Result};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

#[derive(Debug, Clone)]
pub struct Remote {
    pub name: &'static str,
    pub url: String,
    /// 사용자가 읽어 볼 수 있는 원래 배포 페이지.
    pub source: &'static str,
    pub license: &'static str,
    pub size: u64,
    pub sha256: String,
    /// ZIP이면 그 안에서 쓸 파일.
    pub member: Option<&'static str>,
}

/// 배경 제거에 필요한 실행 라이브러리와 모델.
pub fn background() -> [Remote; 2] {
    [
        Remote {
            name: "ONNX Runtime 1.32.0",
            url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip".into(),
            source: "https://github.com/microsoft/onnxruntime",
            license: "MIT",
            size: 96_945_131,
            sha256: "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127".into(),
            member: Some("onnxruntime-win-x64-1.32.0/lib/onnxruntime.dll"),
        },
        Remote {
            name: "BiRefNet lite",
            url: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx".into(),
            source: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX",
            license: "MIT",
            size: 224_005_088,
            sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333".into(),
            member: None,
        },
    ]
}

/// 사용자가 이 파일을 승인했다는 증거. 승인한 해시 목록에 있을 때만 만들어진다.
pub struct Approved<'a>(&'a Remote);

impl Remote {
    pub fn approved(&self, hashes: &BTreeSet<String>) -> Result<Approved<'_>> {
        if hashes.contains(&self.sha256) {
            Ok(Approved(self))
        } else {
            Err(AppError::new(ErrorCode::ApprovalNeeded).with_detail(self.name))
        }
    }

    pub fn path(&self, folder: &Path) -> PathBuf {
        let kind = if self.member.is_some() { "dll" } else { "onnx" };
        folder.join(format!("{}.{kind}", self.sha256))
    }
}

fn changed(name: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::HashMismatch).with_detail(name)
}

fn network(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::NetworkFailed).with_detail(e)
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// 쓰기 직전에 다시 확인한다. 받은 뒤에 바뀌었거나 깨진 모델을 쓰지 않는다.
pub fn verify(file: &Path, sha256: &str) -> Result<()> {
    let mut from = File::open(file)
        .map_err(|_| AppError::new(ErrorCode::ModelMissing).with_detail(file.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match from.read(&mut buffer)? {
            0 => break,
            n => hash.update(&buffer[..n]),
        }
    }
    if hex(hash) == sha256 {
        Ok(())
    } else {
        Err(changed(file.display()))
    }
}

impl Approved<'_> {
    /// 이미 받았으면 그대로 쓰고, 깨졌으면 다시 받는다. 다 받고 해시가 맞을 때만 제 이름을 붙인다.
    pub fn fetch(&self, folder: &Path, cancel: &Cancel) -> Result<PathBuf> {
        let path = self.0.path(folder);
        // ponytail: ZIP에서 꺼낸 파일은 있는지만 본다. 해시는 ZIP의 것이라 비교할 수 없다.
        if path.is_file() && (self.0.member.is_some() || verify(&path, &self.0.sha256).is_ok()) {
            return Ok(path);
        }
        fs::create_dir_all(folder)?;
        let part = path.with_extension("part");
        let done = self
            .download(&part, cancel)
            .and_then(|()| match self.0.member {
                Some(member) => unpack(&part, member, &path),
                None => Ok(fs::rename(&part, &path)?),
            });
        let _ = fs::remove_file(&part);
        done.map(|()| path)
    }

    fn download(&self, part: &Path, cancel: &Cancel) -> Result<()> {
        let file = self.0;
        cancel.check()?;
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            // 시험할 때 쓰는 이 PC의 서버만 예외다.
            .https_only(!file.url.starts_with("http://127.0.0.1:"))
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        let mut body = agent
            .get(&file.url)
            .call()
            .map_err(network)?
            .into_body()
            .into_reader();
        let (mut to, mut hash) = (File::create(part)?, Sha256::new());
        let (mut left, mut buffer) = (file.size, vec![0; 1 << 16]);
        loop {
            cancel.check()?;
            let n = body.read(&mut buffer).map_err(network)?;
            if n == 0 {
                break;
            }
            // 적어 둔 크기보다 길면 끝까지 받지 않는다.
            left = left
                .checked_sub(n as u64)
                .ok_or_else(|| changed(file.name))?;
            hash.update(&buffer[..n]);
            to.write_all(&buffer[..n])?;
        }
        to.sync_all()?;
        if left == 0 && hex(hash) == file.sha256 {
            Ok(())
        } else {
            Err(changed(file.name))
        }
    }
}

/// 해시를 확인한 ZIP에서 파일 하나만 꺼낸다.
fn unpack(zip: &Path, member: &str, to: &Path) -> Result<()> {
    let bad = |e: &dyn std::fmt::Display| changed(format!("{member}: {e}"));
    let mut zip = zip::ZipArchive::new(File::open(zip)?).map_err(|e| bad(&e))?;
    let mut from = zip.by_name(member).map_err(|e| bad(&e))?;
    let new = to.with_extension("new");
    std::io::copy(&mut from, &mut File::create(&new)?)?;
    Ok(fs::rename(new, to)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    /// 요청마다 같은 내용을 주고, 받은 요청의 수를 센다.
    fn server(body: Vec<u8>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                let _ = stream.read(&mut [0; 4096]);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (url, asked)
    }

    fn sha(bytes: &[u8]) -> String {
        hex(Sha256::new_with_prefix(bytes))
    }

    fn remote(url: String, bytes: &[u8]) -> Remote {
        Remote {
            name: "시험",
            url,
            source: "",
            license: "MIT",
            size: bytes.len() as u64,
            sha256: sha(bytes),
            member: None,
        }
    }

    #[test]
    fn tc_m18_09_nothing_is_downloaded_before_approval_and_changed_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("models");
        let (url, asked) = server(b"model".to_vec());
        let file = remote(url.clone(), b"model");
        let none = Cancel::default();
        let mut ok = BTreeSet::new();
        let e = file.approved(&ok).err().unwrap();
        assert_eq!(e.code, ErrorCode::ApprovalNeeded);
        assert_eq!(asked.load(Ordering::SeqCst), 0);

        ok.insert(file.sha256.clone());
        let path = file.approved(&ok).unwrap().fetch(&folder, &none).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"model");
        file.approved(&ok).unwrap().fetch(&folder, &none).unwrap();
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "받은 파일은 다시 받지 않는다"
        );
        verify(&path, &file.sha256).unwrap();
        fs::write(&path, b"modem").unwrap();
        let e = verify(&path, &file.sha256).unwrap_err();
        assert_eq!(e.code, ErrorCode::HashMismatch);

        file.approved(&ok).unwrap().fetch(&folder, &none).unwrap();
        verify(&path, &file.sha256).expect("깨진 파일은 다시 받는다");

        // 서버가 다른 것을 주면 남기지 않는다. 같은 길이, 짧은 것, 긴 것.
        for other in [&b"MODEL"[..], b"mode", b"model and more"] {
            let (url, _) = server(other.to_vec());
            let file = remote(url, b"model");
            let fresh = dir.path().join(sha(other));
            let e = file
                .approved(&ok)
                .unwrap()
                .fetch(&fresh, &none)
                .unwrap_err();
            assert_eq!(e.code, ErrorCode::HashMismatch);
            assert_eq!(fs::read_dir(&fresh).unwrap().count(), 0);
        }
    }

    #[test]
    fn only_the_named_file_is_taken_out_of_a_zip() {
        let dir = tempfile::tempdir().unwrap();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in [("a/lib.dll", "dll"), ("a/other.txt", "x")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let (url, _) = server(bytes.clone());
        let file = Remote {
            member: Some("a/lib.dll"),
            ..remote(url, &bytes)
        };
        let ok = BTreeSet::from([file.sha256.clone()]);
        let approved = file.approved(&ok).unwrap();
        let path = approved.fetch(dir.path(), &Cancel::default()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"dll");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn listed_files_come_from_fixed_https_addresses() {
        for file in background() {
            assert!(file.url.starts_with("https://"), "{}", file.name);
            assert_eq!(file.sha256.len(), 64);
        }
    }
}
