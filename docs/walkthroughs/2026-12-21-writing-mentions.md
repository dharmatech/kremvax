# Walkthrough: writing mentions, and hearing about them

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-21 for commit `41dd440` on the `mentions-writing`
> branch, which builds on the merge of reading mentions after
> v0.1.0-alpha.10. Linux.

The rest of [#7](https://github.com/dharmatech/kremvax/issues/7), as
decided there. When you post, `@nooga` becomes a link to the nooga you
trust, and the post tags them, so they hear about it in **Replies to
you**, whatever groups they subscribe to. An `@word` that names nobody
you trust stays text, and Kremvax says so. A name two people you trust
go by stops the post. A pasted npub mentions anyone.

Four people take part: **you**, subscribed to `test.kremvax`, who trust
**nooga** and **gavr**; nooga, subscribed to nothing; and a **copy**
that borrowed nooga's name. It takes about fifteen minutes, with two
windows side by side.

## 1. Get ready

In the repository, on the branch, build the command, the GUI and the
relay:

```bash
git switch mentions-writing
cargo build -p kremvax-cli -p kremvax-gui
cargo build -p kremvax-client --example local-relay
```

In a first terminal, start a relay on your machine:

```bash
target/debug/examples/local-relay 7791
```

**You should see** `Relay running at ws://127.0.0.1:7791. Press Ctrl-C
to stop.` Leave it running.

Everything else happens in a second terminal, also in the repository:

```bash
export PATH="$PWD/target/debug:$PATH"
RELAY=ws://127.0.0.1:7791
you()   { kremvax --home /tmp/k-you "$@"; }
nooga() { kremvax --home /tmp/k-nooga "$@"; }
gavr()  { kremvax --home /tmp/k-gavr "$@"; }
copy()  { kremvax --home /tmp/k-copy "$@"; }
npub()  { "$1" --json whoami | jq -r .npub; }
```

## 2. Four people

```bash
for p in you nooga gavr copy; do $p init --relay $RELAY > /dev/null; done
you profile set --name you
nooga profile set --name nooga
gavr profile set --name gavr
copy profile set --name nooga
nooga sync
gavr sync
copy sync
you subscribe test.kremvax
you trust $(npub nooga)
you trust $(npub gavr)
you sync
```

**You should see**, after `you sync`, `2 new` from the relay: the
profiles of nooga and gavr, whom you now trust.

## 3. You mention them from the command line

```bash
printf 'Subject: Who wants to try mentions?\n\n@nooga and @gavr, what do you think? @nobody may not know.\n' \
  | you post test.kremvax --file -
you sync
```

**You should see**, after `you post`:

```text
Posted …… (thread in test.kremvax: "Who wants to try mentions?"). It will be sent at the next `kremvax sync`.
Mentioned nooga ✓ and gavr ✓, who can find it once it is sent.
@nobody isn't anyone you trust, so it stays as text. To mention someone you don't trust, paste their npub.
```

## 4. Open both windows

```bash
target/debug/kremvax-gui --home /tmp/k-you &
target/debug/kremvax-gui --home /tmp/k-nooga &
```

Put them side by side. Each says whose it is in its title bar, after
**Kremvax**.

## 5. nooga hears about it

nooga's window syncs as it opens. **You should see** in it:

- in the status line, `Synced at …: 1 new mention of you. You aren't
  subscribed to any groups, so no other posts were fetched.`;
- a **1** beside **Replies to you**.

Choose **Replies to you**. The header says `1 mention in 1 thread, 1
new.`, and the list has your thread with `test.kremvax` beside it, a
group nooga doesn't follow. Open it: `@nooga` and `@gavr` are links,
and `@nobody` is plain text.

## 6. You mention them in a reply

In **your** window, open the thread in `test.kremvax` and choose
**Reply**. Under the quote, write:

```text
Thanks, @nooga and @gavr. And @someone.
```

and post it. The compose form's hint now ends with `@name mentions
someone you trust; paste an npub to mention anyone else.` The quote
holds the links of the post it quotes, as `nostr:npub1…`: a mention in a
quote stays a link, but tells nobody again.

**You should see**, in amber under the top bar: `Mentioned nooga and
gavr, who can find the post once it is sent. @someone isn't anyone you
trust, so it stays as text. To mention someone you don't trust, paste
their npub.` The reply shows `@nooga ✓` and `@gavr ✓`.

In **nooga**'s window, choose **Sync**. **You should see** `1 new
mention of you` in the status line, and the count beside Replies to you
again.

## 7. Two people called nooga

Now you trust the copy too, and sync so that you learn its name:

```bash
you trust $(npub copy)
you sync
```

In **your** window, choose **Reply** on any post, replace the text with
`And now @nooga?`, and post.

**You should see**, in red under the form, `@nooga could mean 2 people
you trust: nooga (npub1…); nooga (npub1…). Paste the npub of the one
you mean instead of @nooga.` Nothing is posted. Choose **Cancel**.

The command line says the same and posts nothing:

```bash
printf 'Subject: Again\n\n@nooga?\n' | you post test.kremvax --file -
```

## 8. nooga's list from the command line

```bash
nooga replies
nooga --json replies | jq -c '.replies[] | {to_your_post, in_your_thread, mentions_you}'
```

**You should see** your thread and your reply, each marked `(mentions
you)`. In the JSON, both are only mentions: `to_your_post` and
`in_your_thread` are false, `mentions_you` true.

## 9. Clean up

Close both windows, stop the relay with Ctrl-C in the first terminal,
then:

```bash
rm -rf /tmp/k-you /tmp/k-nooga /tmp/k-gavr /tmp/k-copy
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-22, dharmatech, Linux.** Claude ran parts 1 to 3 and opened
both windows on the desktop; dharmatech went through parts 5 to 7 in
them. Claude ran the commands in part 7 and part 8. In part 7 the red
error showed in the window, and nothing was posted: your outbox was
empty afterwards. In part 8, nooga's `replies` listed the thread and
the reply, both `(mentions you)`, and the JSON gave each as a mention
only. nooga's sync there still fetched your reply as `1 new mention of
you`, so nooga's window hadn't synced since the reply.
