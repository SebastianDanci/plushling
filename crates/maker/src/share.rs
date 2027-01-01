//! Adding pets other people made, and packing one up to share.

use crate::sheet::{Sheet, read_file, read_picture};
use crate::zip;
use plushling_kit::*;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SHEET: usize = 64 << 20;

pub struct NewPet<'a> {
    pub name: &'a str,
    pub about: &'a str,
    pub sheet: &'a [u8],
    /// Own timing for the resting animation, if it has one.
    pub idle: Vec<u16>,
    /// Takes the place of an earlier pet with the same name.
    pub replace: bool,
}

/// Saves a pet in its own folder.
pub fn save(new: NewPet) -> Result<Pet, String> {
    Sheet::check(read_picture(new.sheet)?)?;
    let name = new
        .name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect::<String>();
    let base = make_id(&name);
    let mut id = base.clone();
    let mut n = 2;
    while !new.replace && pets_dir().join(&id).exists() {
        let same = read_pet(&pets_dir().join(&id))
            .and_then(|p| fs::read(p.sheet).ok())
            .is_some_and(|b| b == new.sheet);
        if same {
            break;
        }
        id = format!("{base}-{n}");
        n += 1;
    }
    let dir = pets_dir().join(&id);
    if new.replace && dir.exists() {
        // The one before is kept, in case the new one turns out worse.
        let old = data_dir().join("replaced").join(&id);
        let _ = fs::remove_dir_all(&old);
        fs::create_dir_all(data_dir().join("replaced")).map_err(|e| e.to_string())?;
        fs::rename(&dir, &old).map_err(|e| format!("could not replace {} ({e})", dir.display()))?;
    }
    let file = if new.sheet.starts_with(b"RIFF") {
        "spritesheet.webp"
    } else {
        "spritesheet.png"
    };
    let list = new
        .idle
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let own = if list.is_empty() {
        String::new()
    } else {
        format!(",\n  \"plushling\": {{ \"idle\": [{list}] }}")
    };
    let meta = format!(
        "{{\n  \"id\": {},\n  \"displayName\": {},\n  \"description\": {},\n  \"spritesheetPath\": \"{file}\"{own}\n}}\n",
        json::quote(&id),
        json::quote(&name),
        json::quote(new.about)
    );
    let put = |f: &str, b: &[u8]| {
        write_whole(&dir.join(f), b)
            .map_err(|e| format!("could not save to {} ({e})", dir.display()))
    };
    put(file, new.sheet)?;
    put("pet.json", meta.as_bytes())?;
    read_pet(&dir).ok_or_else(|| "the pet could not be read back".into())
}

/// What a pet file ends in. Inside, it is a zip with the pet's `pet.json` and
/// its sheet: words and a picture, and nothing that could run.
pub const PET_FILE: &str = "pet";

/// Adds a pet from a pet file, a zip made for Codex, or a finished sheet.
pub fn import(path: &Path) -> Result<Pet, String> {
    let bytes = read_file(path)?;
    let (meta, sheet) = if bytes.starts_with(b"PK") {
        unpack(&bytes)?
    } else {
        (String::new(), bytes)
    };
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = json::get_text(&meta, "displayName")
        .or_else(|| json::get_text(&meta, "id"))
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(stem);
    let about = json::get_text(&meta, "description").unwrap_or_default();
    let idle = json::get(&meta, "plushling")
        .and_then(|p| json::get(p, "idle"))
        .map(|a| {
            json::items(a)
                .iter()
                .filter_map(|n| n.parse().ok())
                .take(6)
                .collect()
        })
        .unwrap_or_default();
    save(NewPet {
        name: &name,
        about: &about,
        sheet: &sheet,
        idle,
        replace: false,
    })
}

/// Takes the two parts of a pet out of its file. Anything else in it is ignored.
fn unpack(bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    let files = zip::list(bytes).ok_or("the file is damaged")?;
    let read = |name: &str, most: usize| {
        let e = files
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("{name} is missing"))?;
        zip::read(bytes, e, most).ok_or_else(|| format!("{name} is damaged or too big to be a pet"))
    };
    let meta_path = files
        .iter()
        .map(|e| e.name.as_str())
        .filter(|n| n.rsplit('/').next() == Some("pet.json"))
        .min_by_key(|n| n.len())
        .ok_or("there is no pet.json in it")?;
    let meta = String::from_utf8_lossy(&read(meta_path, 64 << 10)?).into_owned();
    let sheet =
        json::get_text(&meta, "spritesheetPath").unwrap_or_else(|| "spritesheet.webp".into());
    if !stays_inside(&sheet) {
        return Err("its pet.json points outside its own folder".into());
    }
    let folder = meta_path.strip_suffix("pet.json").unwrap_or_default();
    let sheet = read(
        &format!(
            "{folder}{}",
            sheet.replace('\\', "/").trim_start_matches("./")
        ),
        MAX_SHEET,
    )?;
    Ok((meta, sheet))
}

/// Packs a pet into one pet file that anyone can add.
pub fn export(pet: &Pet, to: &Path) -> Result<PathBuf, String> {
    let mut to = if to.is_dir() {
        to.join(&pet.id)
    } else {
        to.to_path_buf()
    };
    if !to
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(PET_FILE))
    {
        to.add_extension(PET_FILE);
    }
    let mut files = Vec::new();
    for file in [pet.sheet.with_file_name("pet.json"), pet.sheet.clone()] {
        let bytes =
            fs::read(&file).map_err(|e| format!("could not read {} ({e})", file.display()))?;
        files.push((
            format!("{}/{}", pet.id, file.file_name().unwrap().to_string_lossy()),
            bytes,
        ));
    }
    fs::write(&to, zip::write(&files))
        .map_err(|e| format!("could not save {} ({e})", to.display()))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder};

    fn sheet_bytes(shade: u8) -> Vec<u8> {
        let img = RgbaImage::from_fn(1536, 1872, |x, _| {
            if x % 192 > 60 && x % 192 < 120 {
                image::Rgba([shade, 9, 9, 255])
            } else {
                image::Rgba([0; 4])
            }
        });
        let mut out = Vec::new();
        PngEncoder::new(&mut out)
            .write_image(&img, 1536, 1872, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    // One test, because they share the PLUSHLING_HOME setting.
    #[test]
    fn sharing_round_trip_and_bad_files() {
        let home = std::env::temp_dir().join(format!("plushling-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        unsafe { std::env::set_var("PLUSHLING_HOME", &home) };
        let new = |shade, replace| NewPet {
            name: "Mr. \"Pickles\"",
            about: "",
            sheet: Box::leak(sheet_bytes(shade).into_boxed_slice()),
            idle: vec![900, 80],
            replace,
        };

        let pet = save(new(10, false)).unwrap();
        assert_eq!(
            (pet.id.as_str(), pet.name.as_str()),
            ("mr-pickles", "Mr. \"Pickles\"")
        );
        let file = export(&pet, &home).unwrap();
        assert_eq!(file, home.join("mr-pickles.pet"));
        assert_eq!(
            export(&pet, &home.join("Mr. Pickles")).unwrap(),
            home.join("Mr. Pickles.pet")
        );
        assert_eq!(
            import(&file).unwrap().id,
            "mr-pickles",
            "the same pet is not added twice"
        );

        // A different pet with the same name never overwrites the first one.
        assert_eq!(save(new(20, false)).unwrap().id, "mr-pickles-2");
        // Making it again does, and keeps the old one aside.
        assert_eq!(save(new(30, true)).unwrap().id, "mr-pickles");
        assert!(home.join("replaced/mr-pickles/pet.json").is_file());
        let back = import(&file).unwrap();
        assert_eq!(back.id, "mr-pickles-3");
        assert!(
            fs::read_to_string(back.sheet.with_file_name("pet.json"))
                .unwrap()
                .contains("\"idle\": [900, 80]")
        );

        // A file that tries to reach outside its folder, and things that are not pets.
        let evil = home.join("evil.pet");
        let meta = br#"{"id":"../../x","displayName":"x","spritesheetPath":"../../secret.png"}"#;
        fs::write(&evil, zip::write(&[("pet.json".into(), meta.to_vec())])).unwrap();
        assert!(import(&evil).is_err_and(|e| e.contains("outside")));
        let text = home.join("notes.txt");
        fs::write(&text, "hello").unwrap();
        assert!(import(&text).is_err());
        assert!(import(&home.join("nothing-here.pet")).is_err());

        // Claude may run the maker without asking, so it writes nowhere else.
        let inside = home.join("work").join("pip").join("look.png");
        assert_eq!(crate::in_work(&inside.to_string_lossy()).unwrap(), inside);
        let out = format!("{}/work/../settings.json", home.display());
        for other in [out.as_str(), "C:/Windows/win.ini", "look.png"] {
            assert!(crate::in_work(other).is_err(), "{other}");
        }
        fs::remove_dir_all(&home).unwrap();
    }
}
