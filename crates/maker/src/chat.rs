//! Pictures dropped into a chat are kept only inside that chat's own log. This
//! saves them as files, so that they can be worked on.

use crate::sheet::read_picture;
use plushling_kit::*;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

/// The log of the chat that runs this.
fn log() -> Option<PathBuf> {
    let id = env::var("CLAUDE_CODE_SESSION_ID")
        .ok()
        .filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))?;
    let claude = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Settings::load().claude_dir());
    fs::read_dir(claude.join("projects"))
        .ok()?
        .flatten()
        .map(|p| p.path().join(format!("{id}.jsonl")))
        .find(|p| p.is_file())
}

/// The pictures the person put into one message, still written as base64.
/// Pictures Claude looked at itself are left out.
fn attached(line: &str) -> Vec<&str> {
    if !line.contains("\"image\"") {
        return Vec::new();
    }
    let said = json::get(line, "attachment").and_then(|a| json::get(a, "prompt"));
    let typed = || {
        (json::get(line, "type") == Some("\"user\""))
            .then(|| json::get(json::get(line, "message")?, "content"))
            .flatten()
    };
    let parts = said.or_else(typed).map(json::items).unwrap_or_default();
    parts
        .into_iter()
        .filter(|p| json::get(p, "type") == Some("\"image\""))
        .filter_map(|p| json::get(json::get(p, "source")?, "data"))
        .collect()
}

fn decode(base64: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(base64.len() * 3 / 4);
    let (mut hold, mut bits) = (0u32, 0);
    for b in base64.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'"' | b'\\' | b'=' => continue,
            _ => return None,
        };
        hold = (hold << 6 | v as u32) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((hold >> bits) as u8);
        }
    }
    Some(out)
}

/// Saves every picture attached to this chat, and says where.
pub fn save_photos(to: &Path) -> Result<(), String> {
    let log = log().ok_or("this only works from inside a chat with Claude")?;
    let mut lines = BufReader::new(
        fs::File::open(&log).map_err(|e| format!("could not read this chat ({e})"))?,
    );
    let (mut line, mut seen, mut n) = (Vec::new(), HashSet::new(), 0);
    fs::create_dir_all(to).map_err(|e| format!("could not make {} ({e})", to.display()))?;
    while lines
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?
        > 0
    {
        for picture in attached(&String::from_utf8_lossy(&line)) {
            let Some(bytes) = decode(picture).filter(|b| seen.insert(b.clone())) else {
                continue;
            };
            let Ok(img) = read_picture(&bytes) else {
                continue;
            };
            n += 1;
            let kind = match bytes[0] {
                0xff => "jpg",
                b'R' => "webp",
                _ => "png",
            };
            let file = to.join(format!("photo-{n}.{kind}"));
            fs::write(&file, &bytes)
                .map_err(|e| format!("could not save {} ({e})", file.display()))?;
            println!(
                "saved: {} ({} x {})",
                file.display(),
                img.width(),
                img.height()
            );
        }
        line.clear();
    }
    if n == 0 {
        Err("there are no pictures in this chat. Ask for a file instead".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_from_the_person_are_taken() {
        let picture = |data: &str| {
            format!(
                r#"{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{data}"}}}}"#
            )
        };
        let typed = format!(
            r#"{{"parentUuid":null,"type":"user","message":{{"role":"user","content":[{},{{"type":"text","text":"make him a pet"}},{}]}}}}"#,
            picture("aGk="),
            picture("eW8=")
        );
        assert_eq!(attached(&typed), ["\"aGk=\"", "\"eW8=\""]);
        let while_busy = format!(
            r#"{{"attachment":{{"type":"queued_command","prompt":[{}]}},"type":"attachment"}}"#,
            picture("aGk=")
        );
        assert_eq!(attached(&while_busy).len(), 1);
        let looked_at = format!(
            r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","content":[{}]}}]}}}}"#,
            picture("aGk=")
        );
        assert!(attached(&looked_at).is_empty());
        assert!(
            attached(
                r#"{"type":"user","message":{"role":"user","content":"an \"image\" of him"}}"#
            )
            .is_empty()
        );
    }

    #[test]
    fn base64_comes_out_right() {
        assert_eq!(decode("\"aGVsbG8gd29ybGQ=\"").unwrap(), b"hello world");
        assert_eq!(decode("\\/\\/79").unwrap(), [0xff, 0xfe, 0xfd]);
        assert_eq!(decode("not base64!"), None);
    }
}
