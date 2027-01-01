//! Just enough of the zip format: stored and deflated files, which is all that
//! pets are shared with.

pub struct Entry {
    pub name: String,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    at: usize,
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// The list of files in a zip, or None if it is not a zip that can be read.
pub fn list(b: &[u8]) -> Option<Vec<Entry>> {
    let end = (b.len().saturating_sub(65_557)..b.len().checked_sub(21)?)
        .rev()
        .find(|&i| b[i..].starts_with(b"PK\x05\x06"))?;
    let mut at = u32_at(b, end + 16)?;
    let mut out = Vec::new();
    for _ in 0..u16_at(b, end + 10)?.min(2000) {
        if !b.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (name, extra, note) = (
            u16_at(b, at + 28)?,
            u16_at(b, at + 30)?,
            u16_at(b, at + 32)?,
        );
        // Encrypted files are listed but cannot be read.
        let locked = u16_at(b, at + 8)? & 1 == 1;
        out.push(Entry {
            name: String::from_utf8_lossy(b.get(at + 46..at + 46 + name)?).replace('\\', "/"),
            method: if locked {
                u16::MAX
            } else {
                u16_at(b, at + 10)? as u16
            },
            crc: u32_at(b, at + 16)? as u32,
            packed: u32_at(b, at + 20)?,
            size: u32_at(b, at + 24)?,
            at: u32_at(b, at + 42)?,
        });
        at += 46 + name + extra + note;
    }
    Some(out)
}

/// Unpacks one file, refusing anything bigger than `most` bytes.
pub fn read(b: &[u8], e: &Entry, most: usize) -> Option<Vec<u8>> {
    if e.size > most || !b.get(e.at..)?.starts_with(b"PK\x03\x04") {
        return None;
    }
    let start = e.at + 30 + u16_at(b, e.at + 26)? + u16_at(b, e.at + 28)?;
    let packed = b.get(start..start.checked_add(e.packed)?)?;
    let out = match e.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, most).ok()?,
        _ => return None,
    };
    (out.len() == e.size && crc32fast::hash(&out) == e.crc).then_some(out)
}

/// Makes a zip. Pictures are compressed already, so files are simply stored.
pub fn write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        let mut head = Vec::new();
        // Version, UTF-8 names, stored, and a fixed date (1 January 2026).
        for v in [20u16, 0x0800, 0, 0, 0x5C21] {
            head.extend(v.to_le_bytes());
        }
        for v in [crc32fast::hash(data), data.len() as u32, data.len() as u32] {
            head.extend(v.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes());

        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(data);

        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(&head);
        index.extend([0; 10]);
        index.extend(at.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, (files.len() as u16).to_le_bytes());
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n);
    out.extend(n);
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out() {
        let files = vec![
            ("a/pet.json".to_string(), b"{}".to_vec()),
            ("a/ü.png".to_string(), vec![7; 5000]),
        ];
        let z = write(&files);
        let found = list(&z).unwrap();
        assert_eq!(found.len(), 2);
        for (e, (name, data)) in found.iter().zip(&files) {
            assert_eq!(&e.name, name);
            assert_eq!(read(&z, e, 1 << 20).as_ref(), Some(data));
        }
        assert!(read(&z, &found[1], 100).is_none(), "too big is refused");
    }

    #[test]
    fn damaged_zips_never_crash() {
        let z = write(&[("pet.json".into(), vec![1; 300])]);
        let try_it = |b: &[u8]| {
            for e in list(b).into_iter().flatten() {
                let _ = read(b, &e, 1 << 20);
            }
        };
        (0..z.len()).for_each(|n| try_it(&z[..n]));
        for i in 0..z.len() {
            for v in [0, 0x7f, 0xff] {
                let mut b = z.clone();
                b[i] = v;
                try_it(&b);
            }
        }
    }
}
