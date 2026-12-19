# Walkthrough: where your secret key is

> A journal entry, not kept up to date (see [README](README.md)).
> Written 2026-12-19 for commit `f81f5a4` on the `key-location`
> branch, which builds on v0.1.0-alpha.8. Linux.

On 2026-12-19, ggxx-sdf on Reddit, who posts on Kremvax as ggxx, asked
where on their system the private key for their npub is
([#4](https://github.com/dharmatech/kremvax/issues/4)). The
command-line tool said so once, at `init`, and never again; front ends
reading `--json`, such as kremvax.el, couldn't say at all. This branch
makes `kremvax whoami` say where your secret key and config are, and
adds both paths to the JSON of `whoami` and `init`.

It takes about ten minutes. You need `jq` (`sudo apt install jq`).

## 1. Get ready

In the repository, on the branch, build the command and the examples:

```bash
git switch key-location
cargo build -p kremvax-cli
cargo build -p kremvax-client --examples
```

In a first terminal, start a relay on your machine:

```bash
target/debug/examples/local-relay 7780
```

**You should see** `Relay running at ws://127.0.0.1:7780. Press Ctrl-C
to stop.` Leave it running.

Everything else happens in a second terminal, also in the repository:

```bash
export PATH="$PWD/target/debug:$PATH"
export KREMVAX_HOME=/tmp/kremvax-walkthrough/alice
RELAY=ws://127.0.0.1:7780
```

## 2. The help

```bash
kremvax --help | grep -A1 whoami
```

**You should see** `whoami  Show your public key (npub), and where`,
then `your secret key and config are` on the next line.

## 3. A new identity

```bash
kremvax init --relay $RELAY
```

**You should see** `Created a new identity.`, then four lines, as
before this branch: your public key; `Secret key:
/tmp/kremvax-walkthrough/alice/data/secret.key (only you can read it;
keep a backup)`; the config, `/tmp/kremvax-walkthrough/alice/config.toml`;
and your relay.

## 4. Asking again later

```bash
kremvax whoami
ls -l /tmp/kremvax-walkthrough/alice/data/secret.key
head -c 5 /tmp/kremvax-walkthrough/alice/data/secret.key; echo
```

**You should see:**

- The same four lines as `init`, without the indent. Before this
  branch, `whoami` printed the npub alone.
- `-rw-------`: only you can read the file.
- `nsec1`: the start of your secret key. The file holds it on one line,
  in the form other Nostr clients take. Don't print the rest anywhere
  you'd share.

## 5. In JSON

```bash
kremvax --json whoami | jq .
kremvax --json version
kremvax --json whoami | jq -r .secret_key_file
```

**You should see:**

- `pubkey` and `npub` as before, then `secret_key_file` and
  `config_file`.
- `{"version":"0.1.0-alpha.8","features":["json","paths"]}`. A front
  end checks for `paths` to know it gets the two fields. The version
  becomes 0.1.0-alpha.9 at the release.
- The key file's path alone, for a script.

## 6. A relative home

A front end reading a path may not know which folder `kremvax` ran in,
so the paths are always absolute:

```bash
(cd /tmp/kremvax-walkthrough && kremvax --home bob --json init --relay $RELAY | jq -r .secret_key_file)
```

**You should see** `/tmp/kremvax-walkthrough/bob/data/secret.key`,
though you gave only `bob`.

## 7. A key you already have

Bring alice's key into a third home, as if from another Nostr client:

```bash
kremvax --home /tmp/kremvax-walkthrough/carol init --import --relay $RELAY < "$(kremvax --json whoami | jq -r .secret_key_file)"
kremvax --home /tmp/kremvax-walkthrough/carol --json whoami | jq '{npub, secret_key_file}'
kremvax --json whoami | jq -r .npub
```

**You should see:**

- `Using the key you gave.`, then alice's public key and `Secret key:
  /tmp/kremvax-walkthrough/carol/data/secret.key (a copy only you can
  read)`: where the copy went. Then `No profile found on these relays`,
  since alice never set one.
- carol's `whoami` in JSON: the same npub as alice's, on the last line,
  with carol's own key file.

## 8. No relays

```bash
kremvax relay remove $RELAY
kremvax whoami
kremvax relay add $RELAY
```

**You should see** `Relays:      none (add one with kremvax relay add
URL)`, with the command in backquotes, where an empty line would
otherwise be. Then the relay is added back.

## 9. Clean up

Stop the relay with Ctrl-C in the first terminal, then:

```bash
rm -rf /tmp/kremvax-walkthrough
```

Your own home in `~/.local/share/kremvax` was never used.

## Notes from trying it

**2026-12-19, dharmatech, Linux.** Went through every part in two
terminals; everything showed as the walkthrough said.
