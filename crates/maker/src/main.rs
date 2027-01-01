//! Makes, adds, shares and switches pets. It runs for a moment and exits, so
//! the pet on screen never has to carry any of this.

mod bake;
mod chat;
mod cut;
mod photo;
mod pic;
mod share;
mod sheet;
mod shell;
mod snap;
mod split;
mod zip;

use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use plushling_kit::*;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
plushling-maker: make and manage desktop pets for Claude

  make <source> --name <name> [options]    make a pet from a recipe for real photos (.json), a
                                           drawing (.html, .svg), a pose sheet or one picture
      --about <text>           one short sentence about it
      --grid <columns>x<rows>  how the poses are laid out (default: 4x2, or a single picture)
      --strip <animation>=<picture>   use drawn frames for one animation
                               (idle, run-right, run-left, wave, jump, failed, needs-you, working, done)
      --keep-current           do not switch to the new pet
  ruler <photo or recipe.json> <out.png>   the photo with numbered lines over it, for
                               reading off places; the recipe's marks are drawn in, and
                               what will be cut away is darkened
      --area <left,top,right,bottom>   enlarge one part. Give it several times to get
                               several pictures at once: out-1.png, out-2.png and so on
  draw <drawing.html or .svg> <out.png>   turn a drawing into a picture, to look at it
      --size <width>x<height>  how big the page is (default: 1376x768); also for make
  example <drawing.html>       save a finished drawing with all 8 poses, to start from
  prompt                       show a text for a picture tool, to fill in
  photos <folder>              save the pictures attached to this chat as files
  import [file]                add a pet someone shared: a .pet file, a zip made for Codex, or a
                               finished sheet
  export <pet> [file.pet]      save a pet as one file, to share it
  list                         show every pet, and what it was made from
  use <pet>                    switch to a pet
  remove <pet>                 move a pet to the Recycle Bin
  on | off                     show or turn off the pet

ruler, draw, example and photos only save in the folder ~/.plushling/work
";

const ANIMATIONS: [&str; ROWS] = [
    "idle",
    "run-right",
    "run-left",
    "wave",
    "jump",
    "failed",
    "needs-you",
    "working",
    "done",
];

/// Keeps what a pet was made from, so that it can still be changed later on: a
/// recipe with its photos, a drawing, or a picture. It stays apart from the
/// pet, so it is not in the copies people share.
fn keep_source(source: &Path, to: &Path) -> Result<PathBuf, String> {
    let fail = |e: std::io::Error| format!("could not keep what the pet was made from ({e})");
    let kind = source
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let from = source.parent().unwrap_or(Path::new(""));
    let kept = to.join(if is_recipe(source) {
        "recipe.json".into()
    } else {
        format!("drawing.{kind}")
    });
    std::fs::create_dir_all(to).map_err(fail)?;
    if is_recipe(source) && from.canonicalize().ok() != to.canonicalize().ok() {
        let text = std::fs::read_to_string(source).map_err(fail)?;
        let more = bake::POSES
            .iter()
            .filter_map(|p| json::get(json::get(&text, "more")?, p));
        let mut photos: Vec<&str> = std::iter::once(text.as_str())
            .chain(more)
            .filter_map(|r| json::get(r, "photo"))
            .collect();
        photos.sort();
        photos.dedup();
        let mut new = text.clone();
        for (i, raw) in photos.into_iter().enumerate() {
            let photo = from.join(json::text(raw).unwrap_or_default());
            let name = format!(
                "photo-{}.{}",
                i + 1,
                photo.extension().unwrap_or_default().to_string_lossy()
            );
            std::fs::copy(&photo, to.join(&name)).map_err(fail)?;
            new = new.replace(raw, &json::quote(&name));
        }
        write_whole(&kept, new.as_bytes()).map_err(fail)?;
    } else if source.canonicalize().ok() != kept.canonicalize().ok() {
        std::fs::copy(source, &kept).map_err(fail)?;
    }
    // What an earlier version of this pet was made from no longer counts.
    for old in sources(to).into_iter().filter(|s| *s != kept) {
        let _ = std::fs::remove_file(old);
    }
    Ok(kept)
}

/// The recipes and drawings in a folder. There is one for every pet made here.
fn sources(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path());
    all.filter(|p| {
        p.file_name().is_some_and(|n| n == "recipe.json")
            || p.file_stem().is_some_and(|s| s == "drawing")
    })
    .collect()
}

fn recipe_folder(pet: &Pet) -> PathBuf {
    data_dir().join("recipes").join(&pet.id)
}

/// Clears the work folder of what has been there for two weeks.
fn tidy_work() {
    for f in std::fs::read_dir(work_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let age = f
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a.as_secs() > 14 * 86_400) {
            let _ = if f.path().is_dir() {
                std::fs::remove_dir_all(f.path())
            } else {
                std::fs::remove_file(f.path())
            };
        }
    }
}

/// The words and the --options of a command line.
struct Args {
    words: Vec<String>,
    options: Vec<(String, String)>,
}

impl Args {
    fn read(switches: &[&str]) -> Result<Args, String> {
        let (mut words, mut options) = (Vec::new(), Vec::new());
        let mut it = std::env::args().skip(2);
        while let Some(a) = it.next() {
            match a.strip_prefix("--") {
                Some(name) if switches.contains(&name) => {
                    options.push((name.to_string(), String::new()))
                }
                Some(name) => options.push((
                    name.to_string(),
                    it.next().ok_or(format!("--{name} needs a value"))?,
                )),
                None => words.push(at_home(a)),
            }
        }
        Ok(Args { words, options })
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.every(name).pop()
    }

    fn every(&self, name: &str) -> Vec<&str> {
        self.options
            .iter()
            .filter(|o| o.0 == name)
            .map(|o| o.1.as_str())
            .collect()
    }

    fn size(&self) -> Result<(u32, u32), String> {
        let size = self
            .option("size")
            .unwrap_or("1376x768")
            .split_once('x')
            .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)));
        size.filter(|s| (16..=4096).contains(&s.0) && (16..=4096).contains(&s.1))
            .ok_or("--size looks like 1376x768".into())
    }
}

/// `~` is the home folder. Most shells see to that, but not all of them.
fn at_home(word: String) -> String {
    match word.strip_prefix("~/").or(word.strip_prefix("~\\")) {
        Some(rest) => home().join(rest).to_string_lossy().into_owned(),
        None => word,
    }
}

fn find_pet(word: Option<&String>) -> Result<Pet, String> {
    let want = word.ok_or("which pet? Run `list` to see them")?;
    let pets = list_pets();
    let hit = pets
        .iter()
        .find(|p| p.id == *want || p.name.eq_ignore_ascii_case(want))
        .or_else(|| pets.iter().find(|p| p.id == make_id(want)));
    hit.cloned()
        .ok_or_else(|| format!("there is no pet called {want}. Run `list` to see them"))
}

/// Opens a picture and returns the drawings on it.
fn drawings(
    path: &Path,
    grid: Option<(usize, usize)>,
) -> Result<(Vec<Option<pic::Pic>>, cut::Backdrop), String> {
    let img = sheet::open_picture(path)?;
    let back = cut::backdrop(&img);
    let clean = cut::cut(&img, back);
    let shown = clean.pixels().filter(|p| p[3] > 64).count() as f32
        / (clean.width() * clean.height()) as f32;
    if !(0.005..0.97).contains(&shown) {
        return Err(format!(
            "could not tell the character from the background in {}. It needs one flat, bright colour all around the character",
            path.display()
        ));
    }
    Ok((split::poses(&clean, grid), back))
}

fn is_recipe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

fn is_drawing(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["html", "htm", "svg"]
            .iter()
            .any(|d| e.eq_ignore_ascii_case(d))
    })
}

/// Reads a recipe and the photo it is about.
fn photo_and_marks(raw: &str, folder: &Path) -> Result<(image::RgbaImage, photo::Marks), String> {
    let marks = photo::Marks::read(raw)?;
    Ok((
        photo::handy(sheet::open_picture(&folder.join(&marks.photo))?),
        marks,
    ))
}

/// Poses made from real photos. Also returns which of them line up exactly.
fn from_photos(recipe: &Path) -> Result<(Vec<Option<pic::Pic>>, Vec<usize>), String> {
    let text = std::fs::read_to_string(recipe)
        .map_err(|e| format!("could not open {} ({e})", recipe.display()))?;
    let folder = recipe.parent().unwrap_or(Path::new("."));
    let (img, marks) = photo_and_marks(&text, folder)?;
    let (mut poses, light) = photo::poses(&img, &marks)?;
    let mut exact: Vec<usize> = (1..bake::CAST).collect();
    println!("photo: {}", marks.photo);
    println!(
        "light: {light:.2}{}",
        if text.contains("\"light\"") {
            ""
        } else {
            " (worked out from the photo)"
        }
    );
    for (i, name) in bake::POSES.iter().enumerate().skip(1) {
        let Some(raw) = json::get(&text, "more").and_then(|m| json::get(m, name)) else {
            continue;
        };
        let (img, marks) = photo_and_marks(raw, folder).map_err(|e| format!("{name}: {e}"))?;
        poses[i] = Some(
            photo::single(&img, &marks, poses[bake::STAND].as_ref())
                .map_err(|e| format!("{name}: {e}"))?,
        );
        exact.retain(|e| *e != i);
        println!("photo for {name}: {}", marks.photo);
    }
    // One photo from the side does for both directions.
    for (have, want) in [(bake::RIGHT, bake::LEFT), (bake::LEFT, bake::RIGHT)] {
        if !exact.contains(&have) && exact.contains(&want) {
            poses[want] = poses[have].as_ref().map(pic::Pic::mirrored);
            exact.retain(|e| *e != want);
        }
    }
    Ok((poses, exact))
}

fn make(args: &Args) -> Result<(), String> {
    let source = PathBuf::from(args.words.first().ok_or("which picture? See `help`")?);
    let name = args.option("name").ok_or("the pet needs a --name")?;
    tidy_work();
    let grid = match args.option("grid") {
        None => None,
        Some(g) => {
            let parts: Vec<usize> = g
                .split(['x', 'X'])
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            let [c, r] = parts[..] else {
                return Err("--grid looks like 4x2".into());
            };
            if !(1..=8).contains(&c) || !(1..=8).contains(&r) {
                return Err("--grid can be 1x1 to 8x8".into());
            }
            Some((c, r))
        }
    };
    let real = is_recipe(&source);
    let (mut poses, exact, back) = if real {
        let (poses, exact) = from_photos(&source)?;
        (poses, exact, None)
    } else if is_drawing(&source) {
        let picture = std::env::temp_dir().join(format!("plushling-{}.png", std::process::id()));
        shell::draw(&source, &picture, args.size()?)?;
        let drawn = drawings(&picture, grid);
        let _ = std::fs::remove_file(&picture);
        let (poses, back) = drawn?;
        (poses, Vec::new(), Some(back))
    } else {
        let (poses, back) = drawings(&source, grid)?;
        (poses, Vec::new(), Some(back))
    };
    let drawn = poses.len();
    poses.truncate(if real { bake::CAST } else { bake::ON_A_SHEET });
    let found = poses.iter().flatten().count();
    if found == 0 {
        return Err("no character was found in the picture".into());
    }

    let mut strips = bake::Strips::new();
    for value in args.every("strip") {
        let (which, file) = value
            .split_once('=')
            .ok_or("--strip looks like working=frames.png")?;
        let row = ANIMATIONS.iter().position(|a| *a == which).ok_or(format!(
            "there is no animation called {which}. Pick one of: {}",
            ANIMATIONS.join(", ")
        ))?;
        // Strips can have any layout, so the drawings are counted, not assumed.
        let img = sheet::open_picture(Path::new(&at_home(file.into())))?;
        let clean = cut::cut(&img, cut::backdrop(&img));
        let frames = split::in_order(&clean);
        println!("strip {which}: {} frames found", frames.len());
        strips.push((row, frames));
    }

    let img =
        bake::sheet(&poses, &exact, &strips).ok_or("no character was found in the picture")?;
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            &img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    let idle = if strips.iter().any(|s| s.0 == IDLE) {
        Vec::new()
    } else {
        bake::IDLE_MS.to_vec()
    };
    let pet = share::save(share::NewPet {
        name,
        about: args.option("about").unwrap_or(""),
        sheet: &png,
        idle,
        replace: true,
    })?;

    println!("made: {} ({})", pet.name, pet.id);
    if let Some(back) = back {
        println!("background: {}", back.describe());
        if drawn == 1 {
            println!("poses: one picture, so every animation is acted out with it");
        } else {
            println!("poses: {found} of {}", poses.len());
            for (i, _) in poses.iter().enumerate().filter(|p| p.1.is_none()) {
                println!("missing: pose {} ({})", i + 1, bake::POSES[i]);
            }
            if drawn > poses.len() {
                println!(
                    "note: {drawn} drawings were found, and only the first {} are used",
                    poses.len()
                );
            }
        }
    }
    println!(
        "made from: {}",
        keep_source(&source, &recipe_folder(&pet))?.display()
    );
    let sheet = sheet::Sheet::check(img)?;
    for (what, picture) in [
        ("close-up", sheet.closeup()),
        ("every frame", sheet.overview()),
    ] {
        let to = work_dir().join(format!("{}-{}.png", pet.id, what.replace(' ', "-")));
        std::fs::create_dir_all(work_dir())
            .and_then(|_| picture.save(&to).map_err(std::io::Error::other))
            .map_err(|e| format!("could not save {} ({e})", to.display()))?;
        println!("{what}: {}", to.display());
    }
    println!(
        "  close-up, top: standing, blinking, waving, asking; bottom: working, cheering, sad, running"
    );
    println!("  every frame, one row each: {}", ANIMATIONS.join(", "));
    if args.option("keep-current").is_none() {
        switch_to(&pet)?;
    }
    Ok(())
}

fn switch_to(pet: &Pet) -> Result<(), String> {
    change(|s| (s.pet, s.on) = (pet.id.clone(), true))?;
    println!("now using: {}", pet.name);
    shell::show_pet()
}

fn change(edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let mut s = Settings::load();
    edit(&mut s);
    s.save()
        .map_err(|e| format!("could not save the settings ({e})"))
}

/// Claude may run this program without asking the person first. So, apart from
/// pets and pet files, it only writes to the work folder.
fn in_work(word: &str) -> Result<PathBuf, String> {
    let (path, work) = (
        std::path::absolute(word).map_err(|e| e.to_string())?,
        work_dir(),
    );
    if !path.starts_with(&work) {
        return Err(format!(
            "this can only be saved somewhere in {}",
            work.display()
        ));
    }
    std::fs::create_dir_all(path.parent().unwrap_or(&work)).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Saves a photo with numbered lines over it, whole or in enlarged parts.
fn ruler(args: &Args) -> Result<(), String> {
    let [from, to] = &args.words[..] else {
        return Err("ruler needs a photo (or recipe) and a name for the new picture".into());
    };
    let (from, to) = (Path::new(from), in_work(to)?);
    let (img, marks) = if is_recipe(from) {
        let text = std::fs::read_to_string(from)
            .map_err(|e| format!("could not open {} ({e})", from.display()))?;
        let (img, marks) = photo_and_marks(&text, from.parent().unwrap_or(Path::new(".")))?;
        (img, Some(marks))
    } else {
        (sheet::open_picture(from)?, None)
    };
    let numbers = |area: &str| -> Option<[f32; 4]> {
        let list: Vec<f32> = area
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        list.try_into().ok()
    };
    let mut areas = Vec::new();
    for area in args.every("area") {
        areas.push(Some(
            numbers(area).ok_or("--area needs four numbers: left,top,right,bottom")?,
        ));
    }
    if areas.is_empty() {
        areas.push(None);
    }
    for (i, area) in areas.iter().enumerate() {
        let to = match areas.len() {
            1 => to.clone(),
            _ => PathBuf::from(format!("{}-{}.png", to.with_extension("").display(), i + 1)),
        };
        image::DynamicImage::from(photo::ruler(&img, marks.as_ref(), *area))
            .into_rgb8()
            .save_with_format(&to, image::ImageFormat::Png)
            .map_err(|e| format!("could not write {} ({e})", to.display()))?;
        println!("saved: {}", to.display());
    }
    Ok(())
}

fn draw(args: &Args) -> Result<(), String> {
    let [from, to] = &args.words[..] else {
        return Err("draw needs a drawing and a name for the picture".into());
    };
    let to = in_work(to)?;
    shell::draw(Path::new(from), &to, args.size()?)?;
    println!("saved: {}", to.display());
    Ok(())
}

fn example(args: &Args) -> Result<(), String> {
    let to = in_work(
        args.words
            .first()
            .ok_or("example needs a name for the new drawing")?,
    )?;
    write_whole(&to, include_bytes!("../../../pets/Pip.html"))
        .map_err(|e| format!("could not write {} ({e})", to.display()))?;
    println!("saved: {}", to.display());
    Ok(())
}

fn photos(args: &Args) -> Result<(), String> {
    tidy_work();
    let to = args
        .words
        .first()
        .ok_or("photos needs a folder to save them in")?;
    chat::save_photos(&in_work(to)?)
}

fn import(args: &Args) -> Result<(), String> {
    const KINDS: &str = "Pets|*.pet;*.zip;*.png;*.webp|All files|*.*";
    let ask = || shell::choose_file("Choose a pet to add", KINDS, None);
    let Some(path) = args.words.first().map(PathBuf::from).or_else(ask) else {
        return Ok(());
    };
    let pet = share::import(&path).map_err(|e| {
        format!(
            "This is not a pet I can add: {e}.\n\n\
             To turn a picture into a pet, ask Claude with /plushling:create-pet."
        )
    })?;
    println!("added: {} ({})", pet.name, pet.id);
    if args.option("keep-current").is_some() {
        Ok(())
    } else {
        switch_to(&pet)
    }
}

fn export(args: &Args) -> Result<(), String> {
    let pet = find_pet(args.words.first())?;
    let to = match args.words.get(1) {
        Some(p) => PathBuf::from(p),
        None if args.option("window").is_some() => {
            let name = format!("{}.{}", pet.id, share::PET_FILE);
            match shell::choose_file("Save a copy to share", "Pet|*.pet", Some(&name)) {
                Some(p) => p,
                None => return Ok(()),
            }
        }
        None => PathBuf::from("."),
    };
    println!("saved: {}", share::export(&pet, &to)?.display());
    Ok(())
}

fn list() -> Result<(), String> {
    let (pets, now) = (list_pets(), Settings::load().pet);
    let used = pets.iter().position(|p| p.id == now).unwrap_or(0);
    for (i, p) in pets.iter().enumerate() {
        println!(
            "{} {}  ({})",
            if i == used { "*" } else { " " },
            p.name,
            p.id
        );
        for source in sources(&recipe_folder(p)) {
            println!("    made from: {}", source.display());
        }
    }
    Ok(())
}

fn remove(args: &Args) -> Result<(), String> {
    let pet = find_pet(args.words.first())?;
    let dir = pet.sheet.parent().unwrap();
    if !dir.starts_with(pets_dir()) {
        return Err(format!(
            "{} belongs to Codex, so it is left alone",
            pet.name
        ));
    }
    shell::recycle(dir)?;
    if recipe_folder(&pet).is_dir() {
        shell::recycle(&recipe_folder(&pet))?;
    }
    println!("{} is in the Recycle Bin", pet.name);
    shell::tell_pet(MSG_RELOAD);
    Ok(())
}

/// Opens one of the few things the pet has to open, and nothing else.
fn open(args: &Args) -> Result<(), String> {
    match args.words.first().ok_or("open what?")?.as_str() {
        "claude" => shell::open("claude://"),
        "pets" => shell::open(&pets_dir().to_string_lossy()),
        chat => shell::open(&chat_link(chat).ok_or("that is not a chat")?),
    }
}

fn film(args: &Args) -> Result<(), String> {
    let pet = find_pet(args.words.first())?;
    let width = args.words.get(1).and_then(|w| w.parse().ok());
    let width = width
        .filter(|w| (32..=1024).contains(w))
        .ok_or("film needs a width")?;
    sheet::build_film(&pet, width)
}

fn off() -> Result<(), String> {
    change(|s| s.on = false)?;
    shell::tell_pet(MSG_QUIT);
    Ok(())
}

fn say(text: &str) -> Result<(), String> {
    print!("{text}");
    Ok(())
}

fn run() -> Result<(), String> {
    let command = std::env::args().nth(1).unwrap_or_default();
    // `--window` is how the pet calls this: answers then appear in a window.
    let args = Args::read(&["keep-current", "window"])?;
    let result = match command.as_str() {
        "make" => make(&args),
        "ruler" => ruler(&args),
        "draw" => draw(&args),
        "example" => example(&args),
        "prompt" => say(include_str!("image-prompt.md")),
        "photos" => photos(&args),
        "import" => import(&args),
        "export" => export(&args),
        "list" => list(),
        "use" => find_pet(args.words.first()).and_then(|p| switch_to(&p)),
        "remove" => remove(&args),
        "on" => change(|s| s.on = true).and_then(|_| shell::show_pet()),
        "off" => off(),
        // The next two are for the pet itself.
        "film" => film(&args),
        "open" => open(&args),
        "" | "help" => say(HELP),
        other => Err(format!("there is no command called {other}. See `help`")),
    };
    if args.option("window").is_some() {
        result.inspect_err(|e| shell::message(e))
    } else {
        result
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_is_kept_and_takes_the_place_of_what_was_there() {
        let base = std::env::temp_dir().join(format!("plushling-drawing-{}", std::process::id()));
        let kept = base.join("kept");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("Basil.HTML"), "one").unwrap();
        std::fs::write(base.join("basil.png"), "two").unwrap();
        let first = keep_source(&base.join("Basil.HTML"), &kept).unwrap();
        assert_eq!(
            (first.clone(), sources(&kept)),
            (kept.join("drawing.html"), vec![first.clone()])
        );
        // Making it again from the kept drawing changes nothing.
        assert_eq!(keep_source(&first, &kept).unwrap(), first);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "one");
        let second = keep_source(&base.join("basil.png"), &kept).unwrap();
        assert_eq!(sources(&kept), vec![second]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn home_is_written_as_a_wave() {
        assert_eq!(
            at_home("~/a b/c.png".into()),
            home().join("a b/c.png").to_string_lossy()
        );
        for same in ["~", "C:\\a", "Tilde ~/x", "basil"] {
            assert_eq!(at_home(same.into()), same);
        }
    }

    #[test]
    fn a_recipe_is_kept_with_its_photos() {
        let base = std::env::temp_dir().join(format!("plushling-recipe-{}", std::process::id()));
        let (desk, kept) = (base.join("my photos"), base.join("kept"));
        std::fs::create_dir_all(&desk).unwrap();
        std::fs::write(desk.join("IMG 1.JPG"), "front").unwrap();
        std::fs::write(desk.join("b.png"), "side").unwrap();
        let side = json::quote(&desk.join("b.png").to_string_lossy());
        std::fs::write(desk.join("teddy.json"), format!(r#"{{"photo": "IMG 1.JPG", "snap": 4, "more": {{"facing right": {{"photo": {side}}}}}}}"#)).unwrap();

        let recipe = keep_source(&desk.join("teddy.json"), &kept).unwrap();
        let text = std::fs::read_to_string(&recipe).unwrap();
        let side = json::get(json::get(&text, "more").unwrap(), "facing right").unwrap();
        for (raw, want) in [(text.as_str(), "front"), (side, "side")] {
            assert_eq!(
                std::fs::read_to_string(kept.join(json::get_text(raw, "photo").unwrap())).unwrap(),
                want
            );
        }
        assert_eq!(json::get_number(&text, "snap"), Some(4.0));
        // Making it again from the kept recipe changes nothing.
        assert_eq!(keep_source(&recipe, &kept).unwrap(), recipe);
        assert_eq!(std::fs::read_to_string(&recipe).unwrap(), text);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
