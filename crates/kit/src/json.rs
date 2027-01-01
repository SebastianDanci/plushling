//! Just enough JSON. Claude's session files and chat logs are read by walking
//! the text in place, so even a very long chat log line costs no extra memory.

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\n' | b'\r' | b'\t') {
        i += 1;
    }
    i
}

/// Index just past the string that starts at `i` (where the quote is).
fn end_of_string(b: &[u8], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// Index just past the value that starts at `i`.
fn end_of_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => end_of_string(b, i),
        b'{' | b'[' => {
            let (mut depth, mut j) = (0usize, i);
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = end_of_string(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// The raw text of `key`'s value at the top level of an object.
pub fn get<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let obj = obj.trim_start_matches('\u{feff}');
    let b = obj.as_bytes();
    let mut i = skip_space(b, 0);
    if *b.get(i)? != b'{' {
        return None;
    }
    i = skip_space(b, i + 1);
    while *b.get(i)? == b'"' {
        let k = end_of_string(b, i)?;
        let name = &obj[i + 1..k - 1];
        i = skip_space(b, k);
        if *b.get(i)? != b':' {
            return None;
        }
        i = skip_space(b, i + 1);
        let e = end_of_value(b, i)?;
        if name == key {
            return Some(&obj[i..e]);
        }
        i = skip_space(b, e);
        if b.get(i) == Some(&b',') {
            i = skip_space(b, i + 1);
        }
    }
    None
}

/// The raw text of each element of an array.
pub fn items(arr: &str) -> Vec<&str> {
    let b = arr.as_bytes();
    let mut out = Vec::new();
    let mut i = skip_space(b, 0);
    if b.get(i) != Some(&b'[') {
        return out;
    }
    i = skip_space(b, i + 1);
    while i < b.len() && b[i] != b']' {
        let Some(e) = end_of_value(b, i) else { break };
        out.push(&arr[i..e]);
        i = skip_space(b, e);
        if b.get(i) == Some(&b',') {
            i = skip_space(b, i + 1);
        }
    }
    out
}

/// Turns a raw JSON string (with its quotes) into text.
pub fn text(raw: &str) -> Option<String> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    if !inner.contains('\\') {
        return Some(inner.to_string());
    }
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    let hex = |it: &mut std::str::Chars| -> Option<u32> {
        let mut v = 0;
        for _ in 0..4 {
            v = v * 16 + it.next()?.to_digit(16)?;
        }
        Some(v)
    };
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' | 'f' => {}
            'u' => {
                let mut v = hex(&mut it)?;
                if (0xD800..0xDC00).contains(&v) {
                    // A character outside the basic plane comes as two halves.
                    let mut ahead = it.clone();
                    if ahead.next() == Some('\\')
                        && ahead.next() == Some('u')
                        && let Some(lo) = hex(&mut ahead)
                        && (0xDC00..0xE000).contains(&lo)
                    {
                        v = 0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00);
                        it = ahead;
                    }
                }
                out.push(char::from_u32(v).unwrap_or('\u{fffd}'));
            }
            other => out.push(other),
        }
    }
    Some(out)
}

pub fn get_text(obj: &str, key: &str) -> Option<String> {
    text(get(obj, key)?)
}

pub fn get_number(obj: &str, key: &str) -> Option<f64> {
    get(obj, key)?.parse().ok()
}

pub fn get_bool(obj: &str, key: &str) -> Option<bool> {
    match get(obj, key)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Writes text as a JSON string, quotes included.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_session_file() {
        let s = r#"{"pid":16300,"name":"Fix \"login\" \u00e9\ud83d\ude00","nested":{"status":"no"},"list":[1,{"status":"no"}],"status":"busy","ok":true}"#;
        assert_eq!(get_text(s, "status").as_deref(), Some("busy"));
        assert_eq!(get_number(s, "pid"), Some(16300.0));
        assert_eq!(get_text(s, "name").as_deref(), Some("Fix \"login\" é😀"));
        assert_eq!(get_bool(s, "ok"), Some(true));
        assert_eq!(get(s, "missing"), None);
    }

    #[test]
    fn survives_half_written_files() {
        for s in [
            "",
            "{",
            "{\"a\"",
            "{\"a\":",
            "{\"a\":\"unfinished",
            "{\"a\":{\"b\":1",
            "[",
            "nonsense",
            "{\"a\":\"x\\",
        ] {
            assert_eq!(get(s, "status"), None, "{s}");
        }
    }

    #[test]
    fn walks_arrays_and_quotes() {
        assert_eq!(
            items(r#"[ "a]" , {"b":[1,2]}, 3 ]"#),
            vec!["\"a]\"", "{\"b\":[1,2]}", "3"]
        );
        let odd = "a\"b\\c\nd";
        assert_eq!(text(&quote(odd)).as_deref(), Some(odd));
    }
}
