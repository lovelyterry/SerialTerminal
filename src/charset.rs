#![allow(dead_code)]

use encoding_rs::{Decoder, Encoding, UTF_8};

pub const CHARSET_PRESETS: &[&str] = &[
    "UTF-8",
    "GBK",
    "GB18030",
    "Big5",
    "Shift_JIS",
    "EUC-KR",
    "ISO-8859-1",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharsetSpec {
    name: String,
}

impl Default for CharsetSpec {
    fn default() -> Self {
        Self::utf8()
    }
}

impl CharsetSpec {
    pub fn utf8() -> Self {
        Self {
            name: "UTF-8".to_string(),
        }
    }

    pub fn gbk() -> Self {
        Self {
            name: "GBK".to_string(),
        }
    }

    /// Resolve a user-supplied charset name via `encoding_rs`.
    pub fn parse(label: &str) -> Result<Self, String> {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return Err("编码名称不能为空".to_string());
        }
        if trimmed.eq_ignore_ascii_case("utf8") || trimmed.eq_ignore_ascii_case("utf-8") {
            return Ok(Self::utf8());
        }
        if trimmed.eq_ignore_ascii_case("gbk") || trimmed.eq_ignore_ascii_case("gb2312") {
            return Ok(Self::gbk());
        }
        if trimmed.eq_ignore_ascii_case("iso-8859-1") || trimmed.eq_ignore_ascii_case("latin1") {
            return Ok(Self {
                name: "ISO-8859-1".to_string(),
            });
        }
        if let Some(enc) = Encoding::for_label(trimmed.as_bytes()) {
            Ok(Self {
                name: enc.name().to_string(),
            })
        } else {
            Err(format!("不支持的编码: {trimmed}"))
        }
    }

    pub fn label(&self) -> &str {
        &self.name
    }

    pub fn is_utf8(&self) -> bool {
        self.name.eq_ignore_ascii_case("UTF-8")
    }

    pub fn is_gbk(&self) -> bool {
        self.name.eq_ignore_ascii_case("GBK")
    }

    pub fn encoding(&self) -> &'static Encoding {
        Encoding::for_label(self.name.as_bytes()).unwrap_or(UTF_8)
    }

    pub fn new_decoder(&self) -> Decoder {
        self.encoding().new_decoder_without_bom_handling()
    }

    pub fn encode_str(&self, s: &str) -> Vec<u8> {
        if self.is_utf8() {
            return s.as_bytes().to_vec();
        }
        let enc = self.encoding();
        let (cow, _, had_errors) = enc.encode(s);
        if !had_errors {
            return cow.into_owned();
        }
        let mut encoder = enc.new_encoder();
        let mut out = Vec::with_capacity(s.len());
        let mut src = s;
        loop {
            let mut tmp = [0u8; 256];
            let (res, read, written) =
                encoder.encode_from_utf8_without_replacement(src, &mut tmp, true);
            out.extend_from_slice(&tmp[..written]);
            src = &src[read..];
            match res {
                encoding_rs::EncoderResult::InputEmpty => break,
                encoding_rs::EncoderResult::OutputFull => continue,
                encoding_rs::EncoderResult::Unmappable(_) => out.push(b'?'),
            }
        }
        out
    }

    pub fn toggle_utf8_gbk(&self) -> Self {
        if self.is_utf8() {
            Self::gbk()
        } else {
            Self::utf8()
        }
    }

    pub fn cycle_preset(&self, delta: isize) -> Self {
        let idx = CHARSET_PRESETS
            .iter()
            .position(|&p| {
                p.eq_ignore_ascii_case(&self.name)
                    || (p == "ISO-8859-1" && self.name.eq_ignore_ascii_case("windows-1252"))
            })
            .unwrap_or(0) as isize;
        let len = CHARSET_PRESETS.len() as isize;
        let next = CHARSET_PRESETS[((idx + delta).rem_euclid(len)) as usize];
        Self {
            name: next.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_charset_parse_and_encode() {
        let gbk = CharsetSpec::parse("gbk").unwrap();
        assert_eq!(gbk.label(), "GBK");
        let bytes = gbk.encode_str("串口测试");
        let mut dec = gbk.new_decoder();
        let mut out = String::with_capacity(dec.max_utf8_buffer_length(bytes.len()).unwrap_or(64));
        let _ = dec.decode_to_string(&bytes, &mut out, true);
        assert_eq!(out, "串口测试");
        assert!(CharsetSpec::parse("not-a-real-charset").is_err());
    }
}
