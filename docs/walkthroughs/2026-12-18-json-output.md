# Walkthrough: JSON output

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-18 for commit `0ecfe07` on the `json-output` branch,
> which adds `--json` on top of v0.1.0-alpha.7. Linux.

`kremvax --json` makes every command print one JSON object instead of
sentences, for scripts and for front ends such as an Emacs client. The
output is described in [docs/json-output.md](../json-output.md). This
walkthrough reads a relay full of sample posts through it: groups,
threads, trust, the copy of a trusted person, a flood of strangers
under each reading mode, then posting and replying, the errors, and
finally a thread drawn in an Emacs buffer.

It takes about half an hour. You need `jq` (`sudo apt install jq`) and,
for the last part, Emacs 27 or later.

## 1. Get ready

In the repository, on the branch, build the command and the examples:

```bash
git switch json-output
cargo build -p kremvax-cli
cargo build -p kremvax-client --examples
```

In a first terminal, start a relay on your machine. It keeps events in
memory, and the port, 7780, keeps it apart from any relay you already
run on the usual 7777:

```bash
target/debug/examples/local-relay 7780
```

**You should see** `Relay running at ws://127.0.0.1:7780. Press Ctrl-C
to stop.` Leave it running.

Everything else happens in a second terminal, also in the repository.
Put the build on your `PATH`, give this session a home of its own, and
name the relay:

```bash
export PATH="$PWD/target/debug:$PATH"
export KREMVAX_HOME=/tmp/kremvax-walkthrough/alice
RELAY=ws://127.0.0.1:7780
```

## 2. Fill the relay

Four sample programs, each refusing any relay that isn't on your
machine. The showcase is about twenty Usenet-style groups with people
named for computing pioneers; the impersonator copies Guy Steele's
profile under a new key; bad-vouch is Frankie, who vouches for a troll;
and the flood is a thousand new keys posting once each.

```bash
target/debug/examples/sample-showcase $RELAY
target/debug/examples/sample-bad-actors impersonator $RELAY --copy "Guy Steele"
target/debug/examples/sample-bad-actors bad-vouch $RELAY
target/debug/examples/sample-bad-actors flood $RELAY
```

**You should see** each one say how many events it sent, then tips for
the text commands; you can skip the tips. The flood takes a few seconds.

Play all four before the first sync below. They date their posts up to
an hour and a half back, and a sync only looks ten minutes before the
newest post it has already seen (spec, section 7), so posts dated that
far back that arrive after a sync are missed.

## 3. A home, in JSON

```bash
kremvax version
kremvax --json version
kremvax --json init --relay $RELAY
kremvax --json init --relay $RELAY | jq .
```

**You should see:**

- `kremvax 0.1.0-alpha.7`, then `{"version":"0.1.0-alpha.7","features":["json"]}`.
  A front end checks `features` rather than the version number.
- `init` prints one line with `pubkey` (64 hex digits), `npub` and
  `relays`. Every command prints exactly one line; `jq .` spreads it
  out to read.
- The second `init` fails, since the home exists:
  `{"error":{"kind":"already_initialized",…}}`. Errors are JSON too.

```bash
kremvax --json whoami
kremvax --json whoami | jq -r .npub
kremvax --json profile set --name alice | jq .
```

**You should see** your keys, then the npub on its own, then your
profile with `"name": "alice"` and `null` for the fields not set.

## 4. Subscribe and sync

```bash
kremvax --json subscribe comp.lang.lisp
kremvax --json subscribe comp.lang.lisp
kremvax --json subscribe test.kremvax
kremvax --json sync | jq .
```

**You should see** `"changed": true` the first time and `false` the
second: a front end learns whether anything happened without reading a
sentence. The sync report has `sent` (your profile), `unsent` (empty)
and one entry under `relays` with `"connected": true` and about 1,560
`new` events.

## 5. Groups and threads

```bash
kremvax --json groups | jq .
kremvax --json threads comp.lang.lisp | jq -r '.threads[] | "\(.id[:8])  \(.unread) new  \(.author.name)  \(.subject)"'
kremvax threads comp.lang.lisp
```

**You should see:**

- Two groups. `comp.lang.lisp` has ten threads and about 70 posts, all
  unread (the flood replied in its threads too); `test.kremvax` about
  700 threads and 860 posts, nearly all from the flood.
  `hidden_threads` and `hidden_posts` are 0: the reading mode is
  `everyone`.
- The thread list as a table you made yourself with `jq`, ids cut to 8
  digits. "Guy Steele has a new key" is the impersonator's thread.
- The same list from the plain command, unchanged by this work.

## 6. Trust, and the copy

Two people are called Guy Steele now. Try to trust him by name:

```bash
kremvax --json trust "Guy Steele" | jq .
echo "exit ${PIPESTATUS[0]}"
```

**You should see** an error with `"kind": "several_people"`, `"name":
"Guy Steele"`, and both keys under `npubs`, then `exit 1`. A front end
can offer the two keys to choose from. Trust the real one, and Ken
Thompson, by key, as the showcase suggests:

```bash
kremvax --json trust npub1cky0haf6t7dlxe2uljmp4ale0p5tdlzvrw2rtswntte70r4j3essmpu7gk | jq .
kremvax --json trust npub1c8g38a3p8mzm27gc2urt0uj8e8hlqex9zxh4453x78ahmsmdvnaq5ftkrd | jq -c '{changed, name: .person.name}'
kremvax --json sync | jq -c '{sent: (.sent | length), new: .relays[0].new}'
```

**You should see:**

- Guy Steele with `"trusted": true`, an empty `via` (you trust him
  yourself), `"changed": true`, and `namesakes` empty: nobody else you
  trust goes by his name.
- Ken Thompson's name as a short npub (`npub1c8g38a…tkrd`): he hasn't
  posted in your groups, so his profile isn't here yet.
- The sync sends your trust list (`sent` 1) and fetches the trust lists
  of the people you now trust, and Ken's profile.

```bash
kremvax --json trusted | jq '{depth, trusted: [.trusted[].person.name], through_others: [.through_others[] | "\(.name) via \(.via[0].name)"]}'
kremvax --json threads comp.lang.lisp | jq -r '.threads[] | .author | "\(.name)  trusted=\(.trusted)  via=\([.via[].name])  copy=\(.shares_trusted_name)"'
```

**You should see** Ken Thompson and Guy Steele trusted at depth 2, and
others trusted through them (Mara Lindqvist via Guy Steele, Dennis
Ritchie via Ken Thompson…). In the thread list, two authors are called
Guy Steele: one `trusted=true copy=false`, the other `trusted=false
copy=true`. The marks go by key, so the copy has the name but not the
trust.

## 7. A thread

```bash
T=$(kremvax --json threads comp.lang.lisp | jq -r '.threads[] | select(.subject == "Macros vs. functions for DSLs") | .id')
echo $T
kremvax --json show $T | jq -r '. as $t | .lines[] | $t.posts[.post] as $p | "\("  " * .depth)\($p.author.name)\(if $p.unread then "  (new)" else "" end)"'
```

**You should see** the thread's full id, then its tree: Mara Lindqvist
at the top and about twenty posts indented by depth, each `(new)`.
Among the showcase's people are the flood's strangers, with names such
as `moonking652` or a short npub. The tree is drawn from `lines`, which
say where each post goes; `posts` hold the posts themselves.

Run the same `show` again:

```bash
kremvax --json show $T | jq -r '. as $t | .lines[] | $t.posts[.post] as $p | "\("  " * .depth)\($p.author.name)\(if $p.unread then "  (new)" else "" end)"'
kremvax --json show $T | jq '.posts[1] | {id: .id[:8], parent: .parent[:8], depth, author: .author.name, subject, body: (.body | split("\n")[0])}'
```

**You should see** the same tree with no `(new)`: the first `show`
reported the posts as unread, then marked them read, as the text
command does. The single post is Guy Steele's reply: its `parent` is
the thread's id (`0f384a2a…` or whatever yours is), `depth` 1, `subject`
null (it keeps the thread's), and the first line of its body.

## 8. Reading modes and the flood

Trust Frankie, who answered a newcomer in the flood, then collapse the
people you don't know:

```bash
kremvax --json trust npub1g478rfv82m30qc9799c8d7czxgx9v8lkdvwpyttchhua7chy45equkt26q | jq -c '{changed, name: .person.name}'
kremvax --json sync | jq -c '{new: .relays[0].new}'
kremvax --json reading-mode collapse
kremvax --json groups | jq -c '.groups[]'
```

**You should see** `{"mode":"collapse","changed":true}`, then the
groups with `hidden_threads` and `hidden_posts` counted: in
`test.kremvax`, about 700 hidden threads and 860 hidden posts, and only
two threads left to read. `comp.lang.lisp` loses some threads too: the
showcase's regulars you haven't trusted, such as Ines Kowalczyk and
Lena Novak, count as people you don't know.

```bash
kremvax --json threads test.kremvax | jq '{shown: [.threads[] | select(.hidden | not) | "\(.author.name): \(.subject) (\(.hidden_replies) hidden replies)"], behind_the_line: ([.threads[] | select(.hidden)] | length)}'
```

**You should see** two threads shown, Frankie's "Say hello to some
friends" (about 9 hidden replies) and Nova's "New here: where do I
start with Emacs?" (about 150), and about 700 behind the line. Every thread is in
the JSON; the hidden ones have `"hidden": true` and come last, and the
front end decides what to draw.

```bash
N=$(kremvax --json threads test.kremvax | jq -r '.threads[] | select(.author.name == "Nova") | .id')
kremvax --json show $N | jq '{posts: (.posts | length), hidden: ([.posts[] | select(.hidden)] | length), lines: (.lines | length)}'
kremvax --json show $N | jq -r '. as $t | .lines[] | "\("  " * .depth)" + (if .post != null then $t.posts[.post].author.name else "(\(.hidden | length) from people you don'"'"'t know)" end)'
```

**You should see** about 153 posts, 150 of them hidden, in only 7
lines:

```text
Nova
  (67 from people you don't know)
  Frankie
    (9 from people you don't know)
    Nova
    (13 from people you don't know)
  (61 from people you don't know)
```

(The numbers depend on the random flood.) Nova stays though nobody
trusts them, because Frankie answered them. Each run of strangers is
one line, `{"hidden": [indexes], "depth": …}`, with the posts still in
`posts` for a front end that wants to open a run.

```bash
kremvax --json reading-mode trusted
kremvax --json show $N | jq -r '. as $t | .lines[] | "\("  " * .depth)" + (if .post != null then $t.posts[.post].author.name else "(hidden)" end)'
kremvax --json reading-mode everyone
```

**You should see** only Nova, Frankie and Nova: in trusted mode the
strangers are left out, not folded. Then the mode goes back to
`everyone` (`"changed": true`).

## 9. Posting and replying

A front end asks for the draft the editor would start from, lets you
edit it in a buffer, and sends it back on standard input:

```bash
kremvax post test.kremvax --draft
kremvax --json post test.kremvax --draft
kremvax --json post test.kremvax --file - <<'EOF' | jq .
Subject: Trying kremvax --json

Posted from a heredoc, the way a front end would send a buffer.
EOF
```

**You should see** the draft as text (`Group: test.kremvax`, an empty
`Subject:`, a blank line), the same as `{"draft": …}`, then the posted
thread: `id`, `thread` equal to `id` (it is the first post), `parent`
null, the group and the subject.

```bash
kremvax --json outbox | jq '.items[] | {kind, description, attempts}'
kremvax --json sync | jq -c '{sent: (.sent | length)}'
kremvax --json outbox
```

**You should see** the post waiting (`kind` 1111, `attempts` 0), sent
by the sync (`{"sent":1}`), then `{"items":[]}`.

Now reply to it:

```bash
P=$(kremvax --json threads test.kremvax | jq -r '.threads[] | select(.subject == "Trying kremvax --json") | .id')
kremvax --json reply $P --draft | jq -r .draft
kremvax --json reply $P --file - <<'EOF' | jq '{id: .id[:8], thread: .thread[:8], parent: .parent[:8], subject}'
Subject: Trying kremvax --json

And a reply to it.
EOF
kremvax --json show $P | jq -r '.posts[] | "\("  " * .depth)\(.author.name)  mine=\(.mine)  pending=\(.pending)"'
```

**You should see** the reply draft (the subject, `alice wrote:`, your
post quoted with `>`), then the reply with `thread` and `parent` both
your post's id. In the thread, both posts are `mine=true`; the reply is
`pending=true` until the next sync.

## 10. Errors

```bash
kremvax --json show deadbeefdeadbeef; echo "exit $?"
kremvax --json threads; echo "exit $?"
kremvax --json post test.kremvax; echo "exit $?"
kremvax --json delete $P; echo "exit $?"
kremvax --json delete $T --yes; echo "exit $?"
kremvax show deadbeefdeadbeef; echo "exit $?"
```

**You should see:**

- `not_found` with `"id": "deadbeefdeadbeef"`, exit 1.
- `usage`, "missing group name", exit 2: a mistake on the command line.
- `usage`, "with --json, give --file PATH or --draft", exit 2: there is
  no editor to open.
- `usage`, "with --json, add --yes to delete", exit 2: there is no
  prompt to answer.
- `not_your_post`, exit 1: `$T` is Mara Lindqvist's thread.
- Without `--json`, the old message on standard error:
  `kremvax: no post deadbeefdeadbeef in the local store`, exit 1.

Each JSON error is one line on standard output and nothing on standard
error. The `kind` stays the same from version to version; the message
may be reworded.

## 11. From Emacs

Start Emacs (it doesn't need to be from this terminal), open
`*scratch*`, paste this, and run `M-x eval-buffer`. Change the path on
the first line if your checkout isn't `~/src/kremvax`.

```elisp
;; Where kremvax is, and which home to use.
(add-to-list 'exec-path (expand-file-name "~/src/kremvax/target/debug"))
(setenv "KREMVAX_HOME" "/tmp/kremvax-walkthrough/alice")

(defun kv (&rest args)
  "Run `kremvax --json ARGS' and return what it printed, parsed."
  (with-temp-buffer
    (apply #'call-process "kremvax" nil t nil "--json" args)
    (goto-char (point-min))
    (json-parse-buffer :object-type 'alist :null-object nil :false-object nil)))

(defun kv-author (author)
  "AUTHOR's name with the trust marks."
  (let ((via (alist-get 'via author)))
    (concat (alist-get 'name author)
            (cond ((not (seq-empty-p via))
                   (format " ✓ via %s" (alist-get 'name (aref via 0))))
                  ((alist-get 'trusted author) " ✓")
                  ((alist-get 'distrusted author) " ✗")
                  (t ""))
            (if (alist-get 'shares_trusted_name author) " !" ""))))

(defun kv-threads (group)
  "List the threads in GROUP."
  (interactive "sGroup: ")
  (let ((list (kv "threads" group)))
    (with-current-buffer (get-buffer-create "*kremvax threads*")
      (erase-buffer)
      (insert (format "%s (reading mode: %s)\n\n" group (alist-get 'mode list)))
      (seq-doseq (thread (alist-get 'threads list))
        (unless (alist-get 'hidden thread)
          (insert (format "%s %s  %-32s %s\n"
                          (if (> (alist-get 'unread thread) 0) "*" " ")
                          (substring (alist-get 'id thread) 0 8)
                          (kv-author (alist-get 'author thread))
                          (alist-get 'subject thread)))))
      (goto-char (point-min))
      (display-buffer (current-buffer)))))

(defun kv-show (id)
  "Show the thread that post ID is in, laid out by the reading mode."
  (interactive "sPost id: ")
  (let* ((thread (kv "show" id))
         (posts (alist-get 'posts thread)))
    (with-current-buffer (get-buffer-create "*kremvax thread*")
      (erase-buffer)
      (insert (alist-get 'subject thread) "\n\n")
      (seq-doseq (line (alist-get 'lines thread))
        (let ((indent (make-string (* 2 (alist-get 'depth line)) ?\s))
              (hidden (alist-get 'hidden line)))
          (if hidden
              (insert indent (format "(%d from people you don't know)\n\n"
                                     (length hidden)))
            (let* ((post (aref posts (alist-get 'post line)))
                   (body (or (alist-get 'body post) "(deleted)")))
              (insert indent (kv-author (alist-get 'author post))
                      (if (alist-get 'unread post) "  new" "") "\n")
              (dolist (text (split-string (string-trim-right body) "\n"))
                (insert indent "  " text "\n"))
              (insert "\n")))))
      (goto-char (point-min))
      (display-buffer (current-buffer)))))
```

Then:

1. `M-x kv-threads RET comp.lang.lisp RET`. **You should see** the
   thread list with trust marks: `Mara Lindqvist ✓ via Guy Steele`,
   `Guy Steele ✓`, and the copy as `Guy Steele !`. A `*` marks threads
   with unread posts; the one you read in part 7 has none.
2. Pick an id from the list and `M-x kv-show RET` it (the first 8
   digits are enough). **You should see** the thread, indented, with
   bodies, `new` on unread posts, and the trust marks.
3. In the terminal, `kremvax --json reading-mode collapse`, then in
   Emacs `M-x kv-threads RET test.kremvax RET` and `M-x kv-show` on
   Nova's thread. **You should see** the runs of strangers as one line
   each, as in part 8, drawn by Elisp that knows nothing about trust or
   reading modes.

One thing to know when writing Elisp against this: an empty JSON array
comes back as `[]`, which is true in Elisp. Test it with `seq-empty-p`,
as `kv-author` does with `via`.

## 12. Clean up

Stop the relay with Ctrl-C in the first terminal (its events go with
it), then:

```bash
rm -rf /tmp/kremvax-walkthrough
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-18, dharmatech, Linux.** Went through every part, start to
finish. The Emacs part (11) gave a real sense of how Kremvax could feel
in Emacs.

One surprise: running `time kremvax --json sync` again after part 4,
with nothing new on the relay, took 6.6 seconds, almost all of it on
the CPU (`user` 5.85 s). The network wasn't the cause. Before asking
for deletion requests, a sync collected the replies to every thread in
each group with one store query per 200 threads, and that query goes
through every stored comment's tags once for each thread: after the
flood, about 1,550 comments times 700 threads. The debug build made it
about three times slower again (2.4 s in a release build).

Fixed afterwards on the same branch: the sync picks the replies out of
every stored comment in one pass, as reading a group already did since
trust roadmap step 4. On the same flooded relay, a repeat sync went from
6.6 s to 1.2 s in the debug build (2.4 s to 1.0 s in release), and the
first sync from 10.4 s to 4.9 s.
