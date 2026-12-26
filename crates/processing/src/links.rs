//! 다른 파일을 가리키는 형식에서 그 파일들의 이름을 찾는다. 파일을 열지는 않는다.

use resvg::usvg::roxmltree;
use serde_json::Value;

use crate::mesh;

/// 가리키는 이름을 찾으려고 읽는 최대 길이. OBJ는 앞부분에만 적혀 있다.
pub fn bytes_to_read(ext: &str) -> Option<u64> {
    match ext {
        "gltf" | "glb" | "tmx" | "tsx" | "tx" | "ldtk" | "mtl" => Some(64 << 20),
        "obj" => Some(1 << 20),
        // 그림의 이름은 모양 뒤에 있어 끝까지 읽어야 한다.
        "fbx" => Some(mesh::MAX_BYTES),
        _ => None,
    }
}

/// 파일에 적힌 그대로의 이름. 읽을 수 없는 파일이면 비어 있다.
pub fn links(ext: &str, bytes: &[u8]) -> Vec<String> {
    let text = || String::from_utf8_lossy(bytes);
    let mut out = match ext {
        "gltf" => gltf(bytes),
        "glb" => glb(bytes),
        "fbx" => mesh::fbx_links(bytes),
        "obj" => values(&text(), &["mtllib"]),
        "mtl" => values(&text(), &["map_", "bump", "disp", "decal", "refl", "norm"]),
        "tmx" | "tsx" | "tx" => tiled(&text()),
        "ldtk" => serde_json::from_slice(bytes).map_or(vec![], |v| {
            let mut out = vec![];
            ldtk(&v, &mut out);
            out
        }),
        _ => vec![],
    };
    out.retain(|s| !s.is_empty());
    out.sort();
    out.dedup();
    out
}

fn gltf(json: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<Value>(json) else {
        return vec![];
    };
    ["buffers", "images"]
        .iter()
        .filter_map(|key| v[key].as_array())
        .flatten()
        .filter_map(|item| item["uri"].as_str())
        .filter(|uri| !uri.starts_with("data:"))
        .map(percent_decode)
        .collect()
}

/// 머리말 12바이트 다음의 첫 덩어리가 JSON이다.
fn glb(bytes: &[u8]) -> Vec<String> {
    let json = || {
        let len = u32::from_le_bytes(*bytes.get(12..)?.first_chunk()?) as usize;
        (bytes.get(16..20)? == b"JSON").then(|| bytes.get(20..20 + len))?
    };
    json().map_or(vec![], gltf)
}

/// `키 [-옵션 값]... 이름`으로 적힌 줄에서 이름만 꺼낸다.
fn values(text: &str, keys: &[&str]) -> Vec<String> {
    let name = |line: &str| {
        let (key, rest) = line.trim().split_once(char::is_whitespace)?;
        let key = key.to_ascii_lowercase();
        if !keys.iter().any(|k| key.starts_with(k)) {
            return None;
        }
        let rest = rest.trim();
        // 이름에 빈칸이 있을 수 있어, 옵션이 있을 때만 마지막 낱말을 쓴다.
        let name = match rest.starts_with('-') {
            true => rest.split_whitespace().last()?,
            false => rest,
        };
        Some(name.to_owned())
    };
    text.lines().filter_map(name).collect()
}

fn tiled(xml: &str) -> Vec<String> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return vec![];
    };
    doc.descendants()
        .filter_map(|n| match n.tag_name().name() {
            "tileset" | "image" => n.attribute("source"),
            "object" => n.attribute("template"),
            _ => None,
        })
        .map(str::to_owned)
        .collect()
}

fn ldtk(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (key, v) in map {
                match (key.as_str(), v) {
                    ("relPath" | "externalRelPath" | "bgRelPath", Value::String(s)) => {
                        out.push(s.clone());
                    }
                    _ => ldtk(v, out),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|v| ldtk(v, out)),
        _ => {}
    }
}

/// 다른 컴퓨터를 가리키는 이름. 외부 프로그램이 열면 그 컴퓨터에 접속하므로 넘기기 전에 찾는다.
pub fn on_network(ext: &str, bytes: &[u8]) -> Option<String> {
    let names = match ext {
        "fbx" => mesh::fbx_paths(bytes),
        // 이름에 빈칸이 있으면 어디서 시작하는지 모르므로 낱말마다 본다.
        "obj" | "mtl" => String::from_utf8_lossy(bytes)
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#') && (ext == "mtl" || l.starts_with("mtllib")))
            .flat_map(|l| l.split_whitespace().map(str::to_owned))
            .collect(),
        _ => links(ext, bytes),
    };
    let slash = |c: Option<char>| matches!(c, Some('/' | '\\'));
    let away = |name: &String| {
        let mut chars = name.chars();
        slash(chars.next()) && slash(chars.next())
    };
    names.into_iter().find(away)
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_other_computers_are_found() {
        let found = |ext: &str, text: &str| on_network(ext, text.as_bytes());
        let gltf = |uri: &str| found("gltf", &format!(r#"{{"images":[{{"uri":"{uri}"}}]}}"#));
        assert_eq!(gltf("%5C%5Csrv/a.png").as_deref(), Some(r"\\srv/a.png"));
        assert_eq!(gltf("//srv/a.png").as_deref(), Some("//srv/a.png"));
        assert_eq!(gltf("a//b.png"), None);
        let mtl = "map_Kd -s 1 1 1 \\\\srv\\a b.png\n";
        assert_eq!(found("mtl", mtl).as_deref(), Some(r"\\srv\a"));
        assert_eq!(found("mtl", "# //a\nmap_Kd a.png"), None);
        assert_eq!(
            found("obj", "mtllib /\\srv/a.mtl").as_deref(),
            Some("/\\srv/a.mtl")
        );
        assert_eq!(found("obj", "f 1//1 2//2 3//3\nmtllib a.mtl"), None);

        // 글로 된 FBX에서 이름만 바꾼다.
        let fbx = std::fs::read_to_string("../../tests/fixtures/model/robot-text.fbx").unwrap();
        assert_eq!(found("fbx", &fbx), None);
        for key in ["RelativeFilename: \"", "FileName: \""] {
            let bad = fbx.replace(key, &format!("{key}\\\\srv\\"));
            assert_ne!(bad, fbx, "{key}");
            assert!(found("fbx", &bad).unwrap().starts_with(r"\\srv\"), "{key}");
        }
    }

    #[test]
    fn every_format_names_its_files() {
        let json = r#"{"buffers":[{"uri":"a%20b.bin"},{"byteLength":3}],
            "images":[{"uri":"%EC%83%89.png"},{"uri":"data:image/png;base64,AA"},{"bufferView":1}]}"#;
        assert_eq!(links("gltf", json.as_bytes()), ["a b.bin", "색.png"]);
        let mut glb = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(json.as_bytes());
        assert_eq!(links("glb", &glb), ["a b.bin", "색.png"]);
        assert!(links("glb", &glb[..40]).is_empty());

        let obj = b"# mtllib no.mtl\nmtllib my ball.mtl\nv 0 0 0\n";
        assert_eq!(links("obj", obj), ["my ball.mtl"]);
        let fbx = std::fs::read("../../tests/fixtures/model/robot.fbx").unwrap();
        assert_eq!(links("fbx", &fbx), ["robot.png"]);
        assert!(links("fbx", &fbx[..900]).is_empty());
        let mtl = b"newmtl a\nKd 1 1 1\nmap_Kd my color.png\r\nmap_Bump -bm 0.5 n.png\n";
        assert_eq!(links("mtl", mtl), ["my color.png", "n.png"]);

        let tmx = br#"<map><tileset firstgid="1" source="../t/a.tsx"/>
            <tileset><image source="b.png"/></tileset><imagelayer><image source="sky.png"/></imagelayer></map>"#;
        assert_eq!(links("tmx", tmx), ["../t/a.tsx", "b.png", "sky.png"]);
        let ldtk = br#"{"defs":{"tilesets":[{"relPath":"t.png"},{"relPath":null}]},
            "levels":[{"externalRelPath":"w/1.ldtkl","bgRelPath":null}]}"#;
        assert_eq!(links("ldtk", ldtk), ["t.png", "w/1.ldtkl"]);
        assert!(links("tmx", b"<map").is_empty() && links("png", b"mtllib a").is_empty());
    }
}
