//! `kremvax export`: the posts stored here in a file, or a folder of files,
//! that other Nostr programs can load.

use std::fmt::Write as _;
use std::io::{BufWriter, ErrorKind};
use std::path::Path;

use kremvax_client::archive::FolderReport;
use kremvax_client::{Export, ExportQuery, GroupName, Kremvax};

use crate::people::persons;
use crate::{Failure, Res, absolute, json, plural, prefix, print_json, take_flag, take_value};
use crate::{fail, usage};

/// Where the archive went, and how large it is.
enum Saved<'a> {
    Printed(u64),
    File(&'a str, u64),
    Folder(&'a str, FolderReport),
}

/// `kremvax export [PREFIX] [--file PATH | --folder DIR] [--all]`.
pub async fn command(k: &Kremvax, mut args: Vec<String>, json: bool) -> Res {
    // As for `post`, `-` is the terminal or the pipe, not a file.
    let file = take_value(&mut args, "--file")?.filter(|path| path != "-");
    let folder = take_value(&mut args, "--folder")?;
    let all = take_flag(&mut args, "--all");
    let prefix = prefix(args)?;
    if file.is_some() && folder.is_some() {
        return usage("--file and --folder don't go together: run it once for each");
    }
    if let (Some(prefix), Some(_)) = (&prefix, &folder) {
        return usage(format!(
            "--folder takes every group: with {prefix} alone, it would remove the others from \
             an archive that has them. Leave out {prefix}, or use --file"
        ));
    }
    if json && file.is_none() && folder.is_none() {
        return usage(
            "--json needs --file or --folder: without them, the events themselves go to \
             standard output",
        );
    }
    if let Some(path) = file.as_deref().filter(|path| Path::new(path).is_dir()) {
        return usage(format!("{path} is a folder: use --folder for that"));
    }

    let query = ExportQuery { prefix, all };
    let found = k.export(&query).await?;
    if found.archive.is_empty() {
        // Nobody means to empty an archive this way: more likely the group is
        // misspelled, or nothing was fetched yet.
        return Err(Failure::Kind {
            kind: "nothing_to_export",
            message: nothing(&found, query.prefix.as_ref()),
            fields: Box::default(),
        });
    }
    let saved = match (&file, &folder) {
        (Some(path), _) => Saved::File(path, found.archive.save_file(Path::new(path))?),
        (_, Some(dir)) => Saved::Folder(dir, found.archive.save_folder(Path::new(dir))?),
        _ => {
            let mut out = BufWriter::new(std::io::stdout().lock());
            match found.archive.write_to(&mut out) {
                Ok(bytes) => Saved::Printed(bytes),
                // Whoever was reading has seen enough, such as `head`.
                Err(e) if e.kind() == ErrorKind::BrokenPipe => {
                    // What is left in `out` has nowhere to go either.
                    let _ = out.into_parts();
                    return Ok(());
                }
                Err(e) => return fail(format!("standard output: {e}")),
            }
        }
    };
    if json {
        let path = |path: &str| absolute(Path::new(path)).to_string_lossy().into_owned();
        return print_json(&match saved {
            Saved::Folder(dir, report) => json::Exported::to_folder(&found, path(dir), &report),
            Saved::File(file, bytes) => json::Exported::to_file(&found, path(file), bytes),
            Saved::Printed(_) => unreachable!("refused above"),
        });
    }
    let said = render(&found, &saved);
    match saved {
        Saved::Printed(_) => eprint!("{said}"),
        _ => print!("{said}"),
    }
    Ok(())
}

/// Bytes as people read them, in units of 1,000.
fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

/// What was exported, where to, and what wasn't, and why.
fn render(found: &Export, saved: &Saved) -> String {
    let mut out = String::new();
    let (to, size) = match saved {
        Saved::Printed(bytes) => ("standard output", size(*bytes)),
        Saved::File(path, bytes) => (*path, size(*bytes)),
        Saved::Folder(dir, report) => {
            let files = plural(report.files, "file");
            (*dir, format!("{} in {files}", size(report.bytes)))
        }
    };
    let _ = writeln!(
        out,
        "Exported {} by {} in {} to {to} ({size}).",
        plural(found.posts, "post"),
        persons(found.people),
        plural(found.groups.len(), "group"),
    );
    if let Saved::Folder(_, report) = saved {
        let _ = match (report.written, report.removed) {
            (0, 0) => writeln!(out, "It was up to date already: no file changed."),
            (written, 0) => writeln!(out, "{} written.", plural(written, "file")),
            (written, removed) => {
                writeln!(
                    out,
                    "{} written, {removed} removed.",
                    plural(written, "file")
                )
            }
        };
    }
    let with_them: Vec<String> = [
        (found.likes, "like"),
        (found.profiles, "profile"),
        (found.trust_lists, "trust list"),
        (found.deletion_requests, "deletion request"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| plural(n, what))
    .collect();
    if !with_them.is_empty() {
        let _ = writeln!(out, "With them: {}.", with_them.join(", "));
    }
    let left_out = left_out(found);
    if !left_out.is_empty() {
        out.push_str("Left out:\n");
        for reason in left_out {
            let _ = writeln!(out, "  {reason}");
        }
    }
    out.push_str(
        "This covers the posts on this computer. There may be more you haven't fetched.\n",
    );
    out
}

/// Which posts are not in the archive, and why.
fn left_out(found: &Export) -> Vec<String> {
    let left_out = &found.left_out;
    let mode = found.mode;
    [
        (
            left_out.hidden,
            format!("from people you don't know, which your reading mode ({mode}) hides (--all adds them)"),
        ),
        (
            left_out.muted,
            "by people you muted or in threads you muted (--all adds them)".to_string(),
        ),
        (left_out.deleted, "deleted by the author".to_string()),
        (
            left_out.unsent,
            "still to be sent".to_string(),
        ),
        (
            left_out.protected,
            "that only the author may pass on".to_string(),
        ),
        (left_out.expired, "past the date the author set".to_string()),
        (
            left_out.without_thread,
            "in threads whose first post isn't stored here".to_string(),
        ),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, why)| format!("{} {why}", plural(n, "post")))
    .collect()
}

/// Why there is nothing to write.
fn nothing(found: &Export, prefix: Option<&GroupName>) -> String {
    let place = prefix.map_or("any group".to_string(), GroupName::to_string);
    let left_out = left_out(found);
    if left_out.is_empty() {
        return format!("no posts in {place} are stored here, so nothing was written");
    }
    format!(
        "nothing to export from {place}, so nothing was written. Left out: {}",
        left_out.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use kremvax_client::archive::Archive;
    use kremvax_client::{LeftOut, ReadingMode};

    use super::*;

    fn export(posts: usize, left_out: LeftOut) -> Export {
        Export {
            archive: Archive::default(),
            posts,
            people: posts.min(7),
            groups: vec![GroupName::parse("test.kremvax").unwrap()],
            likes: 80,
            deletion_requests: 1,
            profiles: 8,
            trust_lists: 0,
            left_out,
            mode: ReadingMode::Trusted,
        }
    }

    #[test]
    fn it_says_what_went_where() {
        let all_in = export(123, LeftOut::default());
        assert_eq!(
            render(&all_in, &Saved::File("kremvax.jsonl", 249_001)),
            "Exported 123 posts by 7 people in 1 group to kremvax.jsonl (250 KB).\n\
             With them: 80 likes, 8 profiles, 1 deletion request.\n\
             This covers the posts on this computer. There may be more you haven't fetched.\n"
        );
        let second_line = |written, removed| {
            let report = FolderReport {
                files: 14,
                bytes: 1_250_000,
                written,
                removed,
            };
            let said = render(&all_in, &Saved::Folder("archive", report));
            assert!(
                said.starts_with(
                    "Exported 123 posts by 7 people in 1 group to archive (1.2 MB in 14 files).\n"
                ),
                "{said}"
            );
            said.lines().nth(1).unwrap().to_string()
        };
        assert_eq!(
            second_line(0, 0),
            "It was up to date already: no file changed."
        );
        assert_eq!(second_line(14, 0), "14 files written.");
        assert_eq!(second_line(2, 1), "2 files written, 1 removed.");
    }

    #[test]
    fn it_says_what_is_left_out_and_why() {
        let some = export(
            1,
            LeftOut {
                muted: 1,
                hidden: 20,
                deleted: 2,
                unsent: 1,
                protected: 1,
                expired: 1,
                without_thread: 3,
            },
        );
        let said = render(&some, &Saved::Printed(950));
        assert!(
            said.starts_with(
                "Exported 1 post by 1 person in 1 group to standard output (950 bytes)."
            ),
            "{said}"
        );
        let reasons: Vec<&str> = said.lines().skip(3).take(7).collect();
        assert_eq!(
            reasons,
            [
                "  20 posts from people you don't know, which your reading mode (trusted) hides \
                 (--all adds them)",
                "  1 post by people you muted or in threads you muted (--all adds them)",
                "  2 posts deleted by the author",
                "  1 post still to be sent",
                "  1 post that only the author may pass on",
                "  1 post past the date the author set",
                "  3 posts in threads whose first post isn't stored here",
            ]
        );

        let none = export(0, LeftOut::default());
        let comp = GroupName::parse("comp").unwrap();
        assert_eq!(
            nothing(&none, Some(&comp)),
            "no posts in comp are stored here, so nothing was written"
        );
        let muted = export(
            0,
            LeftOut {
                muted: 2,
                ..LeftOut::default()
            },
        );
        assert_eq!(
            nothing(&muted, None),
            "nothing to export from any group, so nothing was written. Left out: 2 posts by \
             people you muted or in threads you muted (--all adds them)"
        );
    }
}
