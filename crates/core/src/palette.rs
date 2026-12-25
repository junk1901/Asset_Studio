use crate::{AppError, ErrorCode, Result};

pub type Color = [u8; 3];

pub const MAX_COLORS: usize = 256;
/// 이보다 큰 파일은 팔레트로 읽지 않는다.
pub const MAX_BYTES: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 한 줄에 `RRGGBB` 하나(Lospec 형식).
    Hex,
    /// GIMP 팔레트.
    Gpl,
}

impl Format {
    /// 카탈로그와 확장자에 쓰는 이름으로 찾는다.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "hex" => Some(Self::Hex),
            "gpl" => Some(Self::Gpl),
            _ => None,
        }
    }
}

fn bad(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::PaletteInvalid).with_detail(detail)
}

/// 색을 파일에 적힌 순서대로 읽는다. 같은 색이 여러 번 있어도 번호를 유지하려고 지우지 않는다.
pub fn parse(bytes: &[u8], format: Format) -> Result<Vec<Color>> {
    if bytes.len() > MAX_BYTES {
        return Err(bad("팔레트 파일이 1MB를 넘습니다"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| bad("UTF-8 텍스트가 아닙니다"))?;
    let mut lines = text.trim_start_matches('\u{feff}').lines().enumerate();
    if format == Format::Gpl && lines.next().is_none_or(|(_, l)| l.trim() != "GIMP Palette") {
        return Err(bad("첫 줄이 'GIMP Palette'가 아닙니다"));
    }
    let mut colors = vec![];
    for (i, line) in lines {
        let line = line.trim();
        let color = match format {
            _ if line.is_empty() => continue,
            Format::Hex => hex_color(line),
            Format::Gpl if line.starts_with(['#']) || is_gpl_header(line) => continue,
            Format::Gpl => gpl_color(line),
        };
        colors.push(color.ok_or_else(|| bad(format!("{}번째 줄: {line}", i + 1)))?);
    }
    if colors.is_empty() || colors.len() > MAX_COLORS {
        return Err(bad(format!("색 {}개, 허용 1~{MAX_COLORS}개", colors.len())));
    }
    Ok(colors)
}

fn is_gpl_header(line: &str) -> bool {
    line.starts_with("Name:") || line.starts_with("Columns:")
}

fn hex_color(line: &str) -> Option<Color> {
    let digits = line.strip_prefix('#').unwrap_or(line);
    // from_str_radix는 '+'도 받아들이므로 글자를 먼저 확인한다.
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn gpl_color(line: &str) -> Option<Color> {
    let mut parts = line.split_whitespace().map(|p| p.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

pub fn write(colors: &[Color], name: &str, format: Format) -> String {
    let mut out = String::new();
    if format == Format::Gpl {
        let name = name.replace(['\r', '\n'], " ");
        out = format!("GIMP Palette\nName: {name}\n#\n");
    }
    for [r, g, b] in colors {
        out += &match format {
            Format::Hex => format!("{r:02x}{g:02x}{b:02x}\n"),
            Format::Gpl => format!("{r:3} {g:3} {b:3}\t#{r:02x}{g:02x}{b:02x}\n"),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [Color; 3] = [[0, 0, 0], [255, 136, 1], [18, 52, 86]];

    #[test]
    fn tc_m04_03_round_trip_keeps_order() {
        for format in [Format::Hex, Format::Gpl] {
            let text = write(&COLORS, "야구 팔레트", format);
            assert_eq!(
                parse(text.as_bytes(), format).unwrap(),
                COLORS,
                "{format:?}"
            );
        }
    }

    #[test]
    fn reads_files_from_other_tools() {
        let hex = "\u{feff}#FF8801\r\n\r\n  123456\r\n";
        assert_eq!(
            parse(hex.as_bytes(), Format::Hex).unwrap(),
            [[255, 136, 1], [18, 52, 86]]
        );
        let gpl = "GIMP Palette\r\nName: x\nColumns: 4\n# 설명\n  0   0   0\tBlack\n255 136 1 Orange tone\n18 52 86\n";
        assert_eq!(parse(gpl.as_bytes(), Format::Gpl).unwrap(), COLORS);
    }

    #[test]
    fn bad_files_name_the_line() {
        for (text, format, line) in [
            ("ff0000\nzz0000", Format::Hex, "2번째 줄"),
            ("ff00", Format::Hex, "1번째 줄"),
            ("+f0000", Format::Hex, "1번째 줄"),
            ("GIMP Palette\n1 2 999", Format::Gpl, "2번째 줄"),
            ("GIMP Palette\n1 2", Format::Gpl, "2번째 줄"),
        ] {
            let e = parse(text.as_bytes(), format).unwrap_err();
            assert_eq!(e.code, ErrorCode::PaletteInvalid);
            assert!(e.detail.unwrap().contains(line), "{text}");
        }
        for (text, format) in [
            ("", Format::Hex),
            ("1 2 3", Format::Gpl),
            ("GIMP Palette\n", Format::Gpl),
        ] {
            assert_eq!(
                parse(text.as_bytes(), format).unwrap_err().code,
                ErrorCode::PaletteInvalid
            );
        }
        assert!(parse("000000\n".repeat(257).as_bytes(), Format::Hex).is_err());
        assert!(parse(&[0xff, 0xfe, 0], Format::Hex).is_err());
    }
}
