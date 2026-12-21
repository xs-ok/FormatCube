//! 背景色工具：标准色预设、十六进制解析与格式化。

/// 透明区域填充的几个标准色预设。
pub const PRESETS: [([u8; 3], &str); 6] = [
    ([255, 255, 255], "白"),
    ([0, 0, 0], "黑"),
    ([128, 128, 128], "灰"),
    ([47, 111, 237], "蓝"),
    ([46, 139, 87], "绿"),
    ([214, 69, 69], "红"),
];

pub fn to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// 接受 `#RRGGBB`、`RRGGBB` 以及三位简写 `#RGB`，忽略首尾空白与大小写。
pub fn parse_hex(input: &str) -> Option<[u8; 3]> {
    let trimmed = input.trim();
    let text = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !text.is_ascii() {
        return None;
    }
    match text.len() {
        3 => {
            let mut out = [0u8; 3];
            for (index, ch) in text.chars().enumerate() {
                out[index] = (ch.to_digit(16)? as u8) * 17;
            }
            Some(out)
        }
        6 => {
            let mut out = [0u8; 3];
            for index in 0..3 {
                out[index] = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
            }
            Some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_hex_with_uppercase_pairs() {
        assert_eq!(to_hex([45, 53, 64]), "#2D3540");
        assert_eq!(to_hex([255, 0, 128]), "#FF0080");
    }

    #[test]
    fn parses_six_and_three_digit_hex() {
        assert_eq!(parse_hex("#2D3540"), Some([45, 53, 64]));
        assert_eq!(parse_hex("2d3540"), Some([45, 53, 64]));
        assert_eq!(parse_hex(" #abc "), Some([170, 187, 204]));
        assert_eq!(parse_hex("fff"), Some([255, 255, 255]));
    }

    #[test]
    fn rejects_invalid_hex() {
        assert_eq!(parse_hex(""), None);
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        assert_eq!(parse_hex("#中文色"), None);
    }
}
