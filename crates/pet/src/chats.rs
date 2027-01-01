//! What every Claude chat on this PC is doing. Claude Code keeps one small
//! file per open chat in `.claude/sessions`; this reads those and nothing else,
//! except the end of a chat's log at the moment it finishes.

use plushling_kit::json;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How long an idle chat stays visible in the hover list (30 minutes).
pub const IDLE_WINDOW_MS: u64 = 30 * 60 * 1000;

/// From least to most urgent.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Mood {
    Idle,
    Working,
    Done,
    Failed,
    NeedsYou,
}

/// One chat as its file describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub pid: u32,
    pub id: String,
    /// The chat's id in the Claude desktop app, if it lives there.
    pub host: String,
    pub name: String,
    pub status: String,
    pub waiting: String,
    /// When the chat started, last received a prompt, and last changed status,
    /// in milliseconds since 1970.
    pub started: u64,
    pub prompted: u64,
    pub stamp: u64,
}

pub fn parse(text: &str) -> Option<Session> {
    let get = |k| json::get_text(text, k).unwrap_or_default();
    let status = get("status");
    let pid = json::get_number(text, "pid")? as u32;
    if pid == 0 || !["busy", "waiting", "idle"].contains(&status.as_str()) {
        return None;
    }
    let mut name = get("name");
    if name.trim().is_empty() {
        name = get("cwd")
            .rsplit(['/', '\\'])
            .find(|p| !p.is_empty())
            .unwrap_or("New chat")
            .to_string();
    }
    let stamp = json::get_number(text, "statusUpdatedAt")
        .or_else(|| json::get_number(text, "updatedAt"))
        .unwrap_or(0.0) as u64;
    Some(Session {
        pid,
        id: get("sessionId"),
        host: get("hostSessionId"),
        name: one_line(&name, 80),
        status,
        waiting: get("waitingFor"),
        started: json::get_number(text, "startedAt").map_or(u64::MAX, |n| n as u64),
        prompted: json::get_number(text, "promptedAt").unwrap_or(0.0) as u64,
        stamp,
    })
}

/// Reads every chat file. Files that are half written are picked up next time.
pub fn read_all(dir: &Path) -> Vec<Session> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter(|p| {
            p.file_stem()
                .is_some_and(|s| s.to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        })
        .filter_map(|p| parse(&fs::read_to_string(p).ok()?))
        .take(48)
        .collect()
}

#[derive(Clone, Debug)]
pub struct Chat {
    pub s: Session,
    pub mood: Mood,
    /// What it last said, once it has finished.
    pub note: String,
    /// The person waved this one away; it stays quiet until it changes again.
    pub quiet: bool,
    /// The person dismissed this chat from the card; it stays hidden until re-engaged.
    pub hidden: bool,
    /// When `mood` became what it is, on the pet's own clock.
    pub since: u64,
}

impl Chat {
    pub fn shown(&self) -> Mood {
        if self.quiet { Mood::Idle } else { self.mood }
    }

    /// True when this chat should appear in the hover card: active, waiting, or
    /// unacknowledged chats always stay up; idle chats drop after 30 minutes
    /// or when dismissed.
    pub fn in_list(&self, unix_ms: u64) -> bool {
        if self.hidden {
            return false;
        }
        if matches!(self.mood, Mood::Working | Mood::NeedsYou)
            || (matches!(self.mood, Mood::Done | Mood::Failed) && !self.quiet)
        {
            return true;
        }
        self.s.stamp > 0 && unix_ms.saturating_sub(self.s.stamp) <= IDLE_WINDOW_MS
    }

    pub fn can_dismiss(&self) -> bool {
        self.shown() != Mood::Idle || !matches!(self.mood, Mood::Working | Mood::NeedsYou)
    }

    pub fn dismiss(&mut self) {
        self.quiet = true;
        if !matches!(self.mood, Mood::Working | Mood::NeedsYou) {
            self.hidden = true;
        }
    }

    /// The line under the chat's name. A chat that was waved away keeps saying
    /// what it does; only old news turns into plain "Idle".
    pub fn line(&self, unix_ms: u64) -> String {
        match self.mood {
            Mood::Done | Mood::Failed if self.quiet => "Idle".into(),
            Mood::Working => match unix_ms.saturating_sub(self.s.stamp) / 60_000 {
                n if self.s.stamp == 0 || n == 0 || n > 1440 => "Working\u{2026}".into(),
                n => format!("Working for {n} min"),
            },
            Mood::NeedsYou => match self.s.waiting.as_str() {
                "permission prompt" | "sandbox request" => "Needs your OK".into(),
                "worker request" => "A helper needs your OK".into(),
                "input needed" => "Has a question for you".into(),
                _ => "Is waiting for you".into(),
            },
            Mood::Done if self.note.is_empty() => "Finished".into(),
            Mood::Failed if self.note.is_empty() => "Ran into a problem".into(),
            Mood::Done | Mood::Failed => self.note.clone(),
            Mood::Idle => "Idle".into(),
        }
    }
}

/// Updates the list from freshly read files. `how_it_ended` is only asked about
/// chats that have just stopped working. True if anything visible changed.
pub fn update(
    chats: &mut Vec<Chat>,
    fresh: Vec<Session>,
    now: u64,
    mut how_it_ended: impl FnMut(&Session) -> Ending,
) -> bool {
    let before = chats.len();
    chats.retain(|c| fresh.iter().any(|f| f.pid == c.s.pid && f.id == c.s.id));
    let mut changed = chats.len() != before;
    for f in fresh {
        let Some(c) = chats
            .iter_mut()
            .find(|c| c.s.pid == f.pid && c.s.id == f.id)
        else {
            let mood = match f.status.as_str() {
                "busy" => Mood::Working,
                "waiting" => Mood::NeedsYou,
                _ => Mood::Idle,
            };
            chats.push(Chat {
                s: f,
                mood,
                note: String::new(),
                quiet: false,
                hidden: false,
                since: now,
            });
            changed = true;
            continue;
        };
        if c.s == f {
            continue;
        }
        let was = c.mood;
        let (mood, note) = match f.status.as_str() {
            "busy" => (Mood::Working, String::new()),
            "waiting" => (Mood::NeedsYou, String::new()),
            _ if matches!(was, Mood::Working | Mood::NeedsYou) => match how_it_ended(&f) {
                Ending::Said(t) => (Mood::Done, t),
                Ending::Error(t) => (Mood::Failed, t),
                Ending::Stopped => (Mood::Idle, String::new()),
            },
            _ => (was, std::mem::take(&mut c.note)),
        };
        if mood != was
            || f.waiting != c.s.waiting
            || (f.prompted > 0 && f.prompted != c.s.prompted)
        {
            c.quiet = false;
            c.hidden = false;
            c.since = now;
        }
        c.mood = mood;
        c.note = note;
        c.s = f;
        changed = true;
    }
    sort(chats);
    changed
}

/// Most urgent first, then most recent.
pub fn sort(chats: &mut [Chat]) {
    chats.sort_by(|a, b| b.shown().cmp(&a.shown()).then(b.s.stamp.cmp(&a.s.stamp)));
}

/// How a turn ended.
#[derive(Debug, PartialEq)]
pub enum Ending {
    Said(String),
    Error(String),
    /// The person stopped it, so there is nothing to tell them.
    Stopped,
}

/// Works out how a turn ended from the last part of the chat's log.
pub fn ending(tail: &str) -> Ending {
    for line in tail.lines().rev() {
        let Some(kind) = json::get_text(line, "type") else {
            continue;
        };
        if json::get_bool(line, "isSidechain") == Some(true) {
            continue;
        }
        let Some(content) = json::get(line, "message").and_then(|m| json::get(m, "content")) else {
            continue;
        };
        let text = json::text(content).or_else(|| {
            let items = json::items(content);
            let last = items
                .iter()
                .rev()
                .find(|i| json::get_text(i, "type").as_deref() == Some("text"))?;
            json::get_text(last, "text")
        });
        match (kind.as_str(), text) {
            ("assistant", Some(t)) if json::get_bool(line, "isApiErrorMessage") == Some(true) => {
                return Ending::Error(gist(&t));
            }
            ("assistant", Some(t)) if !t.trim().is_empty() => return Ending::Said(gist(&t)),
            ("user", Some(t)) if t.starts_with("[Request interrupted") => return Ending::Stopped,
            _ => {}
        }
    }
    Ending::Said(String::new())
}

/// The one line of a reply worth showing: its closing question if it has one,
/// otherwise how it starts.
fn gist(text: &str) -> String {
    let mut fenced = false;
    let lines: Vec<String> = text
        .lines()
        .filter(|l| {
            if l.trim_start().starts_with("```") {
                fenced = !fenced;
                return false;
            }
            !fenced
        })
        .map(plain)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .collect();
    let pick = lines.last().filter(|l| l.ends_with('?')).or(lines.first());
    pick.map(|l| one_line(l, 140)).unwrap_or_default()
}

/// A line without its Markdown marks. Links keep only their words.
fn plain(line: &str) -> String {
    let line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find(['*', '`', '[', ']']) {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        rest = match (rest.as_bytes()[i], after.strip_prefix('(')) {
            (b']', Some(link)) => link.find(')').map_or("", |e| &link[e + 1..]),
            _ => after,
        };
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn one_line(s: &str, most: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(most)
        .collect()
}

/// Finds a chat's log and works out how its last turn ended.
pub fn read_ending(claude: &Path, id: &str) -> Ending {
    find_log(claude, id)
        .and_then(|p| read_tail(&p, 256 << 10))
        .map_or(Ending::Said(String::new()), |t| ending(&t))
}

fn find_log(claude: &Path, id: &str) -> Option<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    let name = format!("{id}.jsonl");
    fs::read_dir(claude.join("projects"))
        .ok()?
        .flatten()
        .map(|d| d.path().join(&name))
        .find(|p| p.is_file())
}

fn read_tail(path: &Path, most: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(most))).ok()?;
    let mut b = Vec::new();
    f.take(most).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(pid: u32, status: &str, stamp: u64) -> Session {
        parse(&format!(r#"{{"pid":{pid},"sessionId":"s{pid}","cwd":"C:\\code\\app","name":"Chat {pid}","status":"{status}","statusUpdatedAt":{stamp}}}"#)).unwrap()
    }

    fn said(_: &Session) -> Ending {
        Ending::Said("All done.".into())
    }

    #[test]
    fn reads_what_it_needs_and_skips_the_rest() {
        let s = parse(r#"{"pid":5,"sessionId":"a","cwd":"C:\\code\\my-app","status":"waiting","waitingFor":"permission prompt","updatedAt":9}"#).unwrap();
        assert_eq!(
            (s.name.as_str(), s.waiting.as_str(), s.stamp),
            ("my-app", "permission prompt", 9)
        );
        assert_eq!(parse(r#"{"pid":5,"status":"something new"}"#), None);
        assert_eq!(parse(r#"{"pid":5,"stat"#), None);
    }

    #[test]
    fn a_chat_goes_through_its_whole_day() {
        let mut c = Vec::new();
        // Chats that were already idle when the pet started are not news.
        update(&mut c, vec![session(1, "idle", 1)], 0, said);
        assert_eq!(c[0].mood, Mood::Idle);
        update(&mut c, vec![session(1, "busy", 2)], 10, said);
        assert_eq!(c[0].mood, Mood::Working);
        assert!(
            !update(&mut c, vec![session(1, "busy", 2)], 11, said),
            "nothing new, nothing to redraw"
        );
        update(&mut c, vec![session(1, "waiting", 3)], 20, said);
        assert_eq!(c[0].mood, Mood::NeedsYou);
        update(&mut c, vec![session(1, "busy", 4)], 30, said);
        update(&mut c, vec![session(1, "idle", 5)], 40, said);
        assert_eq!(
            (c[0].mood, c[0].line(0).as_str(), c[0].since),
            (Mood::Done, "All done.", 40)
        );
        // A later touch of the file keeps the result on show.
        update(&mut c, vec![session(1, "idle", 6)], 50, said);
        assert_eq!(
            (c[0].mood, c[0].line(0).as_str()),
            (Mood::Done, "All done.")
        );
        // Waved away: quiet until something changes.
        c[0].quiet = true;
        assert_eq!((c[0].shown(), c[0].line(0).as_str()), (Mood::Idle, "Idle"));
        update(&mut c, vec![session(1, "busy", 7)], 60, said);
        c[0].quiet = true;
        assert_eq!(
            (c[0].shown(), c[0].line(0).as_str()),
            (Mood::Idle, "Working\u{2026}")
        );
        c[0].quiet = false;
        assert_eq!(c[0].shown(), Mood::Working);
        update(&mut c, vec![session(1, "idle", 8)], 70, |_| Ending::Stopped);
        assert_eq!(
            c[0].mood,
            Mood::Idle,
            "stopping it yourself is not news either"
        );
        update(&mut c, vec![], 80, said);
        assert!(c.is_empty());
    }

    #[test]
    fn the_most_urgent_chat_comes_first() {
        let mut c = Vec::new();
        update(
            &mut c,
            vec![
                session(1, "idle", 9),
                session(2, "busy", 1),
                session(3, "waiting", 1),
                session(4, "busy", 5),
            ],
            0,
            said,
        );
        assert_eq!(
            c.iter().map(|c| c.s.pid).collect::<Vec<_>>(),
            vec![3, 4, 2, 1]
        );
    }

    #[test]
    fn knows_how_a_turn_ended() {
        let line = |kind: &str, extra: &str, text: &str| {
            format!(
                r#"{{"type":"{kind}"{extra},"message":{{"role":"{kind}","content":[{{"type":"text","text":{}}}]}}}}"#,
                json::quote(text)
            )
        };
        let noise = r#"{"type":"file-history-delta","x":1}"#;
        let fine = format!(
            "{}\n{}\n{noise}\n",
            line("user", "", "do it"),
            line(
                "assistant",
                "",
                "**Done.** The [pet](a.rs:3) `works`.\n\nMore."
            )
        );
        assert_eq!(ending(&fine), Ending::Said("Done. The pet works.".into()));
        let asks = line(
            "assistant",
            "",
            "I looked.\n\n```\nnot this?\n```\n\nShall I publish it?",
        );
        assert_eq!(ending(&asks), Ending::Said("Shall I publish it?".into()));
        let broke = line(
            "assistant",
            r#","isApiErrorMessage":true"#,
            "API Error: overloaded",
        );
        assert_eq!(
            ending(&broke),
            Ending::Error("API Error: overloaded".into())
        );
        let stopped = format!(
            "{}\n{}",
            line("assistant", "", "Working on"),
            line("user", "", "[Request interrupted by user]")
        );
        assert_eq!(ending(&stopped), Ending::Stopped);
        let helper = format!(
            "{}\n{}",
            line("assistant", "", "Main answer"),
            line("assistant", r#","isSidechain":true"#, "helper talk")
        );
        assert_eq!(ending(&helper), Ending::Said("Main answer".into()));
        assert_eq!(ending("cut in half\"}}\n"), Ending::Said(String::new()));
    }

    #[test]
    fn idle_chats_expire_after_thirty_minutes() {
        let now = 10_000_000u64;
        let at = |pid, status, stamp| {
            let mut c = Vec::new();
            update(&mut c, vec![session(pid, status, stamp)], 0, said);
            c.pop().unwrap()
        };
        // Recent idle stays; older than 30 min or zero-stamped drops out.
        assert!(at(1, "idle", now - IDLE_WINDOW_MS).in_list(now));
        assert!(!at(2, "idle", now - IDLE_WINDOW_MS - 1).in_list(now));
        assert!(!at(3, "idle", 0).in_list(now));
        // Working, waiting, and unseen finished/error chats never time out.
        assert!(at(4, "busy", now - 3 * IDLE_WINDOW_MS).in_list(now));
        assert!(at(5, "waiting", now - 3 * IDLE_WINDOW_MS).in_list(now));

        let mut done = Vec::new();
        update(&mut done, vec![session(6, "busy", 1)], 0, said);
        update(&mut done, vec![session(6, "idle", 2)], 10, said);
        assert!(done[0].in_list(now));
        done[0].quiet = true;
        assert!(!done[0].in_list(now), "once seen, an old finished chat drops out");
    }

    #[test]
    fn dismissed_chats_stay_hidden_until_reengaged() {
        let now = 5_000_000u64;
        let raw = |status, prompted, stamp| {
            parse(&format!(
                r#"{{"pid":7,"sessionId":"s7","cwd":"C:\\code\\app","name":"Chat 7","status":"{status}","promptedAt":{prompted},"statusUpdatedAt":{stamp}}}"#
            ))
            .unwrap()
        };
        let mut c = Vec::new();
        update(&mut c, vec![raw("idle", 100, now - 1000)], 0, said);
        assert!(c[0].can_dismiss());
        c[0].dismiss();
        assert!(!c[0].in_list(now));

        // Background metadata touch with same promptedAt keeps it dismissed.
        update(&mut c, vec![raw("idle", 100, now)], 10, said);
        assert!(!c[0].in_list(now));

        // Sending a new prompt brings it right back even if a turn ran between polls.
        update(&mut c, vec![raw("idle", 200, now + 50)], 20, said);
        assert!(c[0].in_list(now + 50));

        // Same when dismissed while idle and restarted into busy.
        c[0].dismiss();
        assert!(!c[0].in_list(now + 50));
        update(&mut c, vec![raw("busy", 300, now + 60)], 30, said);
        assert!(c[0].in_list(now + 60));

        // Dismissing while Done hides immediately; finishing again shows Done.
        update(&mut c, vec![raw("idle", 300, now + 70)], 40, said);
        assert_eq!(c[0].mood, Mood::Done);
        c[0].dismiss();
        assert!(c[0].quiet && c[0].hidden);
        assert!(!c[0].in_list(now + 70));

        // Dismissing while Working mutes the pet alert without hiding the active job.
        update(&mut c, vec![raw("busy", 400, now + 80)], 50, said);
        assert!(c[0].in_list(now + 80) && c[0].can_dismiss());
        c[0].dismiss();
        assert!(c[0].quiet && !c[0].hidden && !c[0].can_dismiss());
        assert!(c[0].in_list(now + 80));
    }
}
