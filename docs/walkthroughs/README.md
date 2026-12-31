# Walkthroughs

Step-by-step sessions for trying a part of Kremvax by hand: commands to
type, and what you should see after each.

**They are a journal, not a manual.** Each walkthrough is dated and
names the commit it was written for. It is corrected while it is first
being tried, if a step turns out wrong, and after that it is left as it
was. Later versions of Kremvax may change commands or what they print;
nobody goes back to update an old walkthrough. When a part of Kremvax
needs trying again, a new walkthrough is written. To repeat an old one
exactly, check out the commit it names.

What they have in common:

- **Linux.** The commands are for bash on Linux, run from the root of
  the repository.
- **Nothing real is touched.** Each uses a relay on your own machine
  (the `local-relay` example) and homes under `/tmp` (`KREMVAX_HOME`),
  so your own identity and stores stay as they are, and nothing goes to
  a public relay.
- **The `kremvax` command from the build,** put on your `PATH` for the
  session, so nothing needs installing.
- **Notes at the end** from the people who tried it: what worked, what
  didn't, and what the walkthrough got wrong.

Anyone is welcome to go through one and say how it went: post in
`nostr.apps.kremvax` or open a GitHub issue, naming the walkthrough and
the commit you ran (`git describe --tags --always`).

Files are named `YYYY-MM-DD-topic.md`, so they list in the order they
were written.

| Date | Walkthrough | Written for |
|---|---|---|
| 2026-12-18 | [JSON output](2026-12-18-json-output.md): `kremvax --json`, from the shell and from Emacs | `0ecfe07`, branch `json-output`, after v0.1.0-alpha.7 |
| 2026-12-19 | [Where your secret key is](2026-12-19-key-location.md): `whoami` and the JSON of `whoami` and `init` | `f81f5a4`, branch `key-location`, after v0.1.0-alpha.8 |
| 2026-12-21 | [Replies to you](2026-12-21-replies-to-you.md): issue #1 in two windows, one subscribed to nothing | `f533141`, branch `replies-to-you`, after v0.1.0-alpha.9 |
| 2026-12-21 | [Reading mentions](2026-12-21-reading-mentions.md): `nostr:npub1…` links shown as @name, marked as authors are (issue #7) | `2cc95d7`, branch `mentions-reading`, after v0.1.0-alpha.10 |
| 2026-12-21 | [Writing mentions](2026-12-21-writing-mentions.md): `@name` becomes a mention when you post, and the person hears about it in Replies to you (issue #7) | `41dd440`, branch `mentions-writing`, after the reading-mentions merge |
| 2026-12-22 | [Completing names](2026-12-22-mention-completion.md): typing `@` and a letter lists the people you trust, and picking one puts a chip in the text (issue #8) | `20ec625`, after the update to GPUI Kit 1.1 |
| 2026-12-22 | [Likes](2026-12-22-likes.md): a heart on each post, whose likes count, and a flood of them | `b80d8a1`, branch `likes`, after v0.1.0-alpha.12 |
| 2026-12-22 | [Likes of your posts](2026-12-22-likes-of-your-posts.md): hearing when somebody likes one, in any group, and what isn't news | `66bfc2d`, branch `likes-of-you`, after v0.1.0-alpha.13 |
| 2026-12-23 | [The Flatpak](2026-12-23-flatpak.md): install it, choose a key file and open a link from inside the sandbox | `2453d10`, the first Flatpak, after v0.1.0-alpha.17 |
| 2026-12-23 | [A relay that was down catches up](2026-12-23-missed-relays.md): a post one relay missed reaches it later, in two windows | `5985e1f`, branch `retry-missed-relays`, after v0.1.0-alpha.18 |
| 2026-12-24 | [One post at a time, from the command line](2026-12-24-json-for-emacs.md): what the Emacs client needs for a tree, folded quotes and completed names | `071bdf4`, branch `claude/json-for-emacs-700959`, after v0.1.0-alpha.20 |
| 2026-12-30 | [Older threads](2026-12-30-older-threads.md): a group starts with its newest 100 threads, and **Get more** goes back from there | `a1713b6`, branch `claude/goofy-mendel-7254b0`, after v0.1.0-alpha.26 |
