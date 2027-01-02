//! Archives: posts in files that other Nostr programs can load
//! (`docs/design/post-archive.md`). [`Kremvax::export`](crate::Kremvax::export)
//! chooses what goes into one; this writes it, and reads it back.
//!
//! The format is the one strfry, nak and nostream read and write: a signed
//! event to a line, as JSON. There are two layouts of it.
//!
//! - **One file** with everything, to hand to someone or load into a relay.
//! - **A folder** to publish, in which an update changes few files: one for
//!   each group and month, such as `comp/lang/lisp/2027-01.jsonl`, and
//!   [`PEOPLE_FILE`] for profiles and trust lists. A part of a group's name
//!   has no dot, so these can't be taken for a group.
//!
//! Joined, the files of the folder have the lines of the one file. In each,
//! the oldest event comes first, and of the same second the one with the
//! lowest id, so the same events always give the same bytes.
//!
//! Nothing here is ever half written: a file is written beside the one it
//! replaces, and then takes its place. And nothing is replaced or removed
//! that an export didn't make.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use kremvax_core::GroupName;
use nostr_sdk::prelude::*;

use crate::error::{Error, Result};
use crate::trust::is_trust_list;
use crate::view::utc_date;

/// In a folder, where the profiles and the trust lists are.
pub const PEOPLE_FILE: &str = "people.jsonl";

const EXTENSION: &str = ".jsonl";

/// The longest first line looked at to tell whether a file is an archive.
/// Relays take events of up to a few hundred KB.
const LONGEST_LINE: u64 = 16 * 1024 * 1024;

/// An event in an archive, and where in a folder it goes: with its group, or
/// for a profile or a trust list, `None`.
pub(crate) type Placed = (Event, Option<GroupName>);

/// Events to write to a file or a folder.
#[derive(Debug, Clone, Default)]
pub struct Archive {
    /// Oldest first, and of the same second by id.
    events: Vec<Placed>,
}

/// What saving an archive to a folder did there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderReport {
    /// The files the archive has now, and their size together.
    pub files: usize,
    pub bytes: u64,
    /// How many of them are new or changed.
    pub written: usize,
    /// Files with nothing left in them, which are gone now.
    pub removed: usize,
}

/// What [`read`] found.
#[derive(Debug, Clone, Default)]
pub struct Contents {
    /// The events whose id and signature are right, in the order of the
    /// files and the lines in them.
    pub events: Vec<Event>,
    /// How many lines hold no such event.
    pub bad_lines: usize,
    /// How many files were read.
    pub files: usize,
}

impl Archive {
    pub(crate) fn new(mut events: Vec<Placed>) -> Self {
        events.sort_by_key(|(event, _)| (event.created_at, event.id));
        Self { events }
    }

    /// How many events, and so lines, there are.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The events, in the order of the one file.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter().map(|(event, _)| event)
    }

    /// Write every event to `out`, and return how many bytes that was.
    pub fn write_to(&self, out: &mut dyn Write) -> io::Result<u64> {
        let mut bytes = 0;
        for event in self.events() {
            let mut line = event.as_json();
            line.push('\n');
            out.write_all(line.as_bytes())?;
            bytes += line.len() as u64;
        }
        out.flush()?;
        Ok(bytes)
    }

    /// Save everything to the file `path`, in place of an older archive, and
    /// return its size. Any other file there is left alone, and is the error
    /// [`Error::NotAnArchive`].
    pub fn save_file(&self, path: &Path) -> Result<u64> {
        // Where a link points, rather than the link, is what gets replaced.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !may_replace(&path)? {
            return Err(Error::NotAnArchive { path, found: None });
        }
        replace(&path, |out| self.write_to(out))
    }

    /// Save everything to the folder `dir`, which is made if it isn't there.
    /// An archive that is there already is brought up to date: afterwards
    /// it has these events and no others.
    ///
    /// Only files whose content changes are written, and only files an
    /// export made are replaced or removed. When `dir` has anything else in
    /// it, that is the error [`Error::NotAnArchive`], and nothing is changed.
    /// Files that may be beside an archive are left alone: a README, a
    /// license, and whatever starts with a dot, such as `.git`.
    pub fn save_folder(&self, dir: &Path) -> Result<FolderReport> {
        let mut files: BTreeMap<PathBuf, String> = BTreeMap::new();
        for (event, group) in &self.events {
            let contents = files.entry(place(event, group.as_ref())).or_default();
            contents.push_str(&event.as_json());
            contents.push('\n');
        }

        fs::create_dir_all(dir).map_err(|e| Error::File(dir.to_path_buf(), e))?;
        let mut there = There::default();
        there.look(dir, Path::new(""), "")?;
        // Everything is looked at before anything is changed.
        let (mut same, mut gone) = (HashSet::new(), Vec::new());
        for path in &there.files {
            let old = fs::read(dir.join(path)).map_err(|e| Error::File(dir.join(path), e))?;
            let new = files.get(path);
            if new.is_some_and(|new| new.as_bytes() == old) {
                same.insert(path);
                continue;
            }
            if !made_by_export(path, &old) {
                return Err(not_an_archive(dir, path));
            }
            if new.is_none() {
                gone.push(path);
            }
        }

        let mut report = FolderReport {
            files: files.len(),
            bytes: files.values().map(|contents| contents.len() as u64).sum(),
            written: 0,
            removed: gone.len(),
        };
        for (path, contents) in files.iter().filter(|(path, _)| !same.contains(path)) {
            let path = dir.join(path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| Error::File(parent.to_path_buf(), e))?;
            }
            replace(&path, |out| out.write_all(contents.as_bytes()))?;
            report.written += 1;
        }
        for path in gone.into_iter().chain(&there.leftovers) {
            fs::remove_file(dir.join(path)).map_err(|e| Error::File(dir.join(path), e))?;
            // And the folders that leaves empty: others can't be removed.
            let parents = path.ancestors().skip(1);
            for parent in parents.take_while(|p| !p.as_os_str().is_empty()) {
                if fs::remove_dir(dir.join(parent)).is_err() {
                    break;
                }
            }
        }
        Ok(report)
    }
}

/// Read an archive, a file or a folder with `.jsonl` files at any depth, by
/// whatever program wrote it. Every event is checked, and the lines that
/// hold none are counted and left out.
pub fn read(path: &Path) -> Result<Contents> {
    let mut files = Vec::new();
    jsonl_files(path, &mut files).map_err(|e| Error::File(path.to_path_buf(), e))?;
    let mut contents = Contents {
        files: files.len(),
        ..Contents::default()
    };
    for path in files {
        let bytes = fs::read(&path).map_err(|e| Error::File(path, e))?;
        for line in lines(&bytes) {
            match event(line).filter(|e| e.verify().is_ok()) {
                Some(event) => contents.events.push(event),
                None => contents.bad_lines += 1,
            }
        }
    }
    Ok(contents)
}

/// `path` if it is a file, and the `.jsonl` files in and under it if it is
/// a folder, by name.
fn jsonl_files(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !fs::metadata(path)?.is_dir() {
        files.push(path.to_path_buf());
        return Ok(());
    }
    for entry in entries(path)? {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let kind = entry.file_type()?;
        let wanted = kind.is_dir() || (kind.is_file() && name.ends_with(EXTENSION));
        if wanted && !name.starts_with('.') {
            jsonl_files(&entry.path(), files)?;
        }
    }
    Ok(())
}

/// What is in a folder, by name.
fn entries(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

/// The lines that aren't empty.
fn lines(contents: &[u8]) -> impl Iterator<Item = &[u8]> {
    contents
        .split(|b| *b == b'\n')
        .map(<[u8]>::trim_ascii)
        .filter(|line| !line.is_empty())
}

/// The event on a line, which may have been tampered with.
fn event(line: &[u8]) -> Option<Event> {
    Event::from_json(std::str::from_utf8(line).ok()?).ok()
}

/// Where in a folder an event goes.
fn place(event: &Event, group: Option<&GroupName>) -> PathBuf {
    match group {
        None => PathBuf::from(PEOPLE_FILE),
        Some(group) => {
            let mut path: PathBuf = group.as_str().split('.').collect();
            path.push(month_file(event.created_at));
            path
        }
    }
}

/// The file for a month: `2027-01.jsonl`, in UTC.
fn month_file(t: Timestamp) -> String {
    let date = utc_date(t);
    let month = date
        .rsplit_once('-')
        .map_or(date.as_str(), |(month, _)| month);
    format!("{month}{EXTENSION}")
}

fn is_month_file(name: &str) -> bool {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    name.strip_suffix(EXTENSION)
        .and_then(|month| month.rsplit_once('-'))
        .is_some_and(|(year, month)| {
            year.len() >= 4
                && digits(year)
                && month.len() == 2
                && digits(month)
                && ("01"..="12").contains(&month)
        })
}

/// What a folder holds that an export made, by its name. Paths are relative
/// to the folder.
#[derive(Debug, Default)]
struct There {
    files: Vec<PathBuf>,
    /// Files that an export was writing when something stopped it.
    leftovers: Vec<PathBuf>,
}

impl There {
    /// Look at what is in the folder `inside` of `dir`, which is that of
    /// `group`, or `dir` itself. Anything that can't be from an export and
    /// may not be beside one is an error.
    fn look(&mut self, dir: &Path, inside: &Path, group: &str) -> Result<()> {
        let here = dir.join(inside);
        let failed = |e| Error::File(here.clone(), e);
        for entry in entries(&here).map_err(failed)? {
            let path = inside.join(entry.file_name());
            let kind = entry.file_type().map_err(failed)?;
            let name = entry.file_name();
            let name = name.to_str().unwrap_or_default();
            let ours = |name: &str| match group {
                "" => name == PEOPLE_FILE,
                _ => is_month_file(name),
            };
            if kind.is_file() && ours(name) {
                self.files.push(path);
            } else if kind.is_file() && being_written(name).is_some_and(ours) {
                self.leftovers.push(path);
            } else if name.starts_with('.') || (kind.is_file() && is_about(name)) {
                // Not ours, and welcome.
            } else if let Some(group) = subgroup(group, name).filter(|_| kind.is_dir()) {
                self.look(dir, &path, &group)?;
            } else {
                return Err(not_an_archive(dir, &path));
            }
        }
        Ok(())
    }
}

/// The group whose files are in the folder `name` in that of `group`.
fn subgroup(group: &str, name: &str) -> Option<String> {
    let full = match group {
        "" => name.to_string(),
        _ => format!("{group}.{name}"),
    };
    let valid = !name.contains('.') && GroupName::parse(&full).is_ok_and(|g| g.as_str() == full);
    valid.then_some(full)
}

/// Whether a file says something about what is beside it: `README.md`,
/// `LICENSE-MIT`.
fn is_about(name: &str) -> bool {
    let word = name.split(['.', '-']).next().unwrap_or_default();
    ["README", "LICENSE", "LICENCE", "COPYING"]
        .iter()
        .any(|about| word.eq_ignore_ascii_case(about))
}

/// Whether an export can have written `contents` to the file `path` of a
/// folder. Names alone don't say: some other program may keep its own logs
/// in `logs/2027-01.jsonl`.
fn made_by_export(path: &Path, contents: &[u8]) -> bool {
    let name = path.file_name().unwrap_or_default();
    let of_people = name == PEOPLE_FILE;
    lines(contents).all(|line| {
        event(line).is_some_and(|e| match e.kind {
            Kind::Comment | Kind::Reaction | Kind::EventDeletion => {
                !of_people && name == month_file(e.created_at).as_str()
            }
            Kind::Metadata => of_people,
            _ => of_people && is_trust_list(&e),
        })
    })
}

/// Whether an export may write to the file `path`: when nothing is there, or
/// an empty file, or one that starts as an archive does.
fn may_replace(path: &Path) -> Result<bool> {
    let failed = |e| Error::File(path.to_path_buf(), e);
    match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(failed(e)),
        Ok(there) if !there.is_file() => return Ok(false),
        Ok(there) if there.len() == 0 => return Ok(true),
        Ok(_) => {}
    }
    let file = fs::File::open(path).map_err(failed)?;
    let mut line = Vec::new();
    BufReader::new(file.take(LONGEST_LINE))
        .read_until(b'\n', &mut line)
        .map_err(failed)?;
    Ok(event(&line).is_some())
}

/// Write a file beside `path`, and put it in the place of `path` once it is
/// whole.
fn replace<T>(path: &Path, write: impl FnOnce(&mut dyn Write) -> io::Result<T>) -> Result<T> {
    let failed = |e| Error::File(path.to_path_buf(), e);
    let Some(name) = path.file_name() else {
        return Err(failed(io::ErrorKind::InvalidFilename.into()));
    };
    // Each program has its own, so that two at once can't mix theirs.
    let mut beside = OsString::from(".");
    beside.push(name);
    beside.push(format!(".{}{WRITING}", std::process::id()));
    let beside = path.with_file_name(beside);
    let written = (|| {
        let mut out = BufWriter::new(fs::File::create(&beside)?);
        let written = write(&mut out)?;
        out.into_inner()?.sync_all()?;
        fs::rename(&beside, path)?;
        Ok(written)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written.map_err(failed)
}

/// The end of the name of a file that is being written.
const WRITING: &str = ".writing";

/// The name of the file that `name` is to replace, as [`replace`] makes it.
fn being_written(name: &str) -> Option<&str> {
    let (name, program) = name
        .strip_prefix('.')?
        .strip_suffix(WRITING)?
        .rsplit_once('.')?;
    program.parse::<u32>().is_ok().then_some(name)
}

fn not_an_archive(dir: &Path, found: &Path) -> Error {
    Error::NotAnArchive {
        path: dir.to_path_buf(),
        found: Some(found.to_path_buf()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_has_a_file_in_the_folder_of_its_group() {
        let keys = Keys::generate();
        let at = |secs: u64| {
            EventBuilder::new(Kind::Comment, "")
                .custom_created_at(Timestamp::from(secs))
                .finalize(&keys)
                .unwrap()
        };
        let group = |name: &str| GroupName::parse(name).unwrap();
        // The last second of 2026 in UTC, and the first of 2027.
        for (secs, name, path) in [
            (
                1_798_761_599,
                "comp.lang.lisp",
                "comp/lang/lisp/2026-12.jsonl",
            ),
            (
                1_798_761_600,
                "comp.lang.lisp",
                "comp/lang/lisp/2027-01.jsonl",
            ),
            (1_798_761_600, "asknostr", "asknostr/2027-01.jsonl"),
            (0, "a.2027-01", "a/2027-01/1970-01.jsonl"),
        ] {
            let path = Path::new(path);
            let event = at(secs);
            assert_eq!(place(&event, Some(&group(name))), path);
            let file = path.file_name().unwrap().to_str().unwrap();
            assert!(is_month_file(file), "{file}");
        }
        assert_eq!(place(&at(0), None), Path::new("people.jsonl"));
    }

    #[test]
    fn only_names_an_export_gives_are_its_own() {
        for name in [
            "2027-01",
            "2027-1.jsonl",
            "2027-00.jsonl",
            "2027-13.jsonl",
            "2027-+1.jsonl",
            "27-01.jsonl",
            "x2027-01.jsonl",
            "2027-01-02.jsonl",
            "people.jsonl",
        ] {
            assert!(!is_month_file(name), "{name}");
        }
        assert_eq!(subgroup("", "comp").as_deref(), Some("comp"));
        assert_eq!(subgroup("comp", "lang").as_deref(), Some("comp.lang"));
        for name in ["lang.lisp", "Lang", "_site", "my photos", ""] {
            assert_eq!(subgroup("comp", name), None, "{name}");
        }
        for name in ["README", "readme.txt", "README.md", "LICENSE-MIT"] {
            assert!(is_about(name), "{name}");
        }
        assert!(!is_about("readings.txt"));
        assert_eq!(
            being_written(".2027-01.jsonl.4711.writing"),
            Some("2027-01.jsonl")
        );
        assert_eq!(being_written(".2027-01.jsonl.swp"), None);
        assert_eq!(being_written("2027-01.jsonl.4711.writing"), None);
    }
}
