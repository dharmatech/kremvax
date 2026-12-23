# Keys and signers: what other clients do, and what Kremvax should do

Date: 2026-12-17. Status: a survey and a proposal. Nothing here is
decided beyond what 0.1.0-alpha.6 shipped: the key is a file readable
only by its owner, made by Kremvax or imported from another client
(spec section 8). NIP-5F, a signer on the same computer, was added on
2026-12-23 (section 6.1, and where other sections point to it).

This note answers three questions:

1. Do experienced Nostr users expect a client to use a remote signer
   (NIP-46), or is a key file normal?
2. What do other clients, native desktop clients above all, do with the
   private key?
3. What should Kremvax add, and in what order?

## Summary

- No major client requires a remote signer. Every one surveyed accepts
  a pasted nsec, except Coracle, which removed it after a leak in 2024.
- The command-line tools (algia, noscl, nostr-commander-rs, nostui) keep
  a plain nsec in a config file. Notedeck, Damus's own desktop client,
  keeps the key in a file encrypted under a passphrase built into its
  code, which is plain text in practice.
- Most graphical clients keep the key in the OS keychain or the mobile
  keystore. On desktops the keychain has been troublesome: Notedeck
  stopped using it by default in 2026, and Amethyst's notes describe
  Linux keyrings failing silently.
- NIP-46 is a common option: every web client has it, as do Amethyst
  Desktop, Coop, Nostur, 0xchat, Nostrmo and others. Damus, Primal's
  apps, Notedeck and Gossip can't log in through one.
- Importing an encrypted key (ncryptsec, NIP-49) is a minority feature,
  found mostly in clients for experienced users.
- So a key file won't look ridiculous to most experienced users. What
  they are likely to look for is a way to log in with a `bunker://`
  address, and a way to bring an ncryptsec.
- A new draft, NIP-5F, lets programs use a signer app on the same
  computer with no relays in between. It suits Kremvax well, but isn't
  an accepted standard yet (section 6.1).

The proposal (section 9): keep the file as the default; accept an
ncryptsec when importing; then add logging in with a remote signer;
leave the OS keyring and encrypted storage for later.

## 1. How the survey was done

Three research passes on 2026-12-17 read each client's repository
(default branch as of mid-December 2026), docs and release notes. Three
claims were checked again by hand in the source:

- Notedeck's built-in passphrase (`ESECKEY_PASS = "notedeck"` in
  `crates/notedeck/src/keypair_tokens.rs`);
- Gossip's NIP support table (`docs/NIP_SUPPORT.md`: NIP-46 "partial: as
  signer, not as client", NIP-49 full);
- Amber Desktop's Linux packages and local relay (`desktop/README.md`).

The rest carry a source link but were not checked twice. Clients change
quickly: check again before relying on a detail.

## 2. Native desktop clients

| Client | Platforms | Key at rest | Logs in through a remote signer | First run |
|---|---|---|---|---|
| Gossip | Linux, macOS, Windows | Encrypted under a passphrase the user sets (NIP-49), asked at every start | No; it can act as a signer for other apps | Make a key and a passphrase; import nsec, hex or ncryptsec; npub |
| Notedeck (Damus) | Linux, macOS, Windows, Android | A file: an ncryptsec under the passphrase "notedeck", so plain in practice. OS keychain only with `--use-keystore` | No | npub, NIP-05 or nsec |
| Amethyst Desktop | Linux, macOS, Windows | OS keyring, falling back to a file encrypted with a password (NIP-49) | Yes (`bunker://`, `nostrconnect://`), and it can act as a signer | nsec or npub, bunker address, QR code |
| Coop | Linux, macOS, Windows | OS keyring, falling back to a plain file | Yes; its first screen leads with a QR code for a signer app | Signer QR code; or nsec, ncryptsec, bunker address; or make a key |
| Nostrmo | Linux, macOS, Windows | OS secure storage (macOS Keychain; libsecret on Linux) | Yes (bunker) | Make a key; nsec, hex, npub, NIP-05 or bunker |
| 0xchat | Linux, macOS, Windows, mobile | "Encrypted" in a local database, under a random password stored in the same record, so plain in practice | Yes (`bunker://`, QR code) | Make a key; nsec or bunker; QR code |
| Nostur (macOS) | macOS, iOS | Keychain, synced through iCloud | Yes (`bunker://`) | NIP-05, npub, nsec or signer address |
| Damus (macOS) | macOS, iOS | Keychain | No | nsec or npub, or make a key |
| Lume (last release Nov 2024, being rewritten) | Linux, macOS, Windows | OS keyring | Yes (bunker) | nsec or ncryptsec, bunker, npub |

Notes:

- **Gossip** says keys are kept "encrypted under a passphrase on disk,
  requiring that passphrase on startup"; an empty passphrase is
  allowed, with a warning. Its library has a remote-signer client, but
  the GUI doesn't use it.
  https://github.com/mikedilger/gossip/blob/master/README.md,
  https://github.com/mikedilger/gossip/blob/master/docs/NIP_SUPPORT.md
- **Notedeck** used the keychain by default until 2026-07-01, then
  switched to a file because "the macOS keychain ... can misbehave
  (repeated prompts / access failures)". No NIP-46 code was found.
  https://github.com/damus-io/notedeck/blob/master/crates/notedeck/src/storage/account_storage.rs,
  https://damus.io/notedeck/notedeck-v0.11.0.html
- **Amethyst Desktop** (v1.22.2, 2026-12-09) uses the macOS Keychain,
  Windows Credential Manager or Linux Secret Service/KWallet, and
  otherwise a password file. Its design notes list keyring trouble:
  release builds that "never reached the keyring", silent failures,
  locked keyrings, a "macOS prompt storm". It became a NIP-46 signer,
  with a tray mode, on 2026-11-20.
  https://github.com/vitorpamplona/amethyst/blob/main/commons/plans/2026-10-12-desktop-key-storage.md,
  https://github.com/vitorpamplona/amethyst/blob/main/desktopApp/plans/2026-11-20-nip46-signer-background.md
- **Coop** writes a plain file at `config_dir()/.keys` in debug builds,
  with `DISABLE_KEYRING`, or when the keyring fails. Its onboarding links
  to nsec.app, Amber and Aegis. Last release v0.3.0 (Dec 2025).
  https://github.com/lumehq/coop/blob/master/crates/key_store/src/lib.rs
- **0xchat** stores `defaultPassword` beside `encryptedPrivKey`.
  https://github.com/0xchat-app/0xchat-app-main/blob/main/packages/0xchat-core/lib/src/account/account.dart
- **Nostrmo** moved keys out of its settings file into secure storage.
  Its author also makes Nowser, a desktop and mobile signer.
  https://github.com/haorendashu/nostrmo/blob/main/lib/provider/secure_storage_util.dart,
  https://github.com/haorendashu/nowser
- **Nostur**: https://github.com/nostur-com/nostur-ios-public/blob/main/Nostur/Accounts/AccountManager.swift
- **Damus**: https://github.com/damus-io/damus/blob/master/damus/Core/Nostr/Keys.swift
- **Flotilla** has a desktop build only for development; it keeps
  secrets in the OS keyring and "never uses Linux's insecure
  `basic_text` backend".
  https://github.com/coracle-social/flotilla/blob/master/README.md

## 3. Mobile clients

| Client | Login options | Key at rest |
|---|---|---|
| Damus (iOS) | Make a key; nsec or hex; npub or NIP-05 to read only. No NIP-46, no ncryptsec | Keychain |
| Primal (iOS) | Make a key; nsec; npub. A NIP-46 signer for other apps, but can't log in through one | Keychain, optionally synced through iCloud |
| Primal (Android) | Make a key; nsec; npub; Amber (NIP-55). Also a signer for others | Encrypted with a key in the Android Keystore |
| Amethyst (Android) | Make a key; nsec; ncryptsec; npub; NIP-55. NIP-46 login is in the code but may not be released yet | Sealed with the Android Keystore |
| Nostur (iOS) | Make a key; nsec; npub; NIP-05; `bunker://` | Keychain |
| Olas | nsec; `bunker://`; NIP-55 | Probably secure storage (unconfirmed) |
| YakiHonne | nsec, npub, hex; Amber; NIP-46 (QR and bunker); Google login | Keychain or Keystore |
| 0xchat | Make a key; nsec; `bunker://`; QR code; Amber; Aegis | As on desktop: plain in practice |

On mobile, pasting an nsec is the normal path, usually beside "create
account", and on Android the signer app Amber (NIP-55) is standard.
Damus closed its NIP-46 request as "not planned" in February 2026.

- Damus: https://github.com/damus-io/damus/issues/2820
- Primal iOS: https://github.com/PrimalHQ/primal-ios-app/blob/main/Primal/State/Managers/SmallManagers/ICloudKeychainManager.swift
- Primal Android: https://github.com/PrimalHQ/primal-android-app/blob/main/app/src/main/kotlin/net/primal/android/user/domain/Credential.kt
- Amethyst: https://github.com/vitorpamplona/amethyst/blob/main/amethyst/src/main/java/com/vitorpamplona/amethyst/AccountKeyStore.kt
- YakiHonne: https://github.com/YakiHonne/mobile-app/blob/main/lib/views/logify_view/widgets/signin_view.dart

## 4. Web clients

| Client | Login options | Recommended | Key at rest |
|---|---|---|---|
| Primal web | NIP-07, NIP-46, nsec, npub | Extension; the nsec tab says "This login method is insecure" | Browser storage, optionally under a PIN |
| Coracle | NIP-07, NIP-55, NIP-46. No nsec | Extension, then signer apps | Browser storage |
| Jumble | NIP-07, NIP-55, NIP-46, Google, nsec (optionally saved as ncryptsec), npub | Extension or Android signer | Browser storage; the desktop build uses the OS keychain |
| noStrudel | NIP-07, Amber, USB hardware signer, NIP-46, nsec or ncryptsec, npub | Extension; warns "Using secret keys is insecure" | Browser storage, optionally as ncryptsec |
| Snort | NIP-07, one field for nsec, hex, npub, NIP-05 or `bunker://` | Extension | Browser storage, plain |
| Iris | Iris Login, remote signer, NIP-07, nsec, npub | Iris Login, then remote signer | Browser storage |
| Flotilla | NIP-07, NIP-55, NIP-46, email, nsec or ncryptsec | Signer; the key option is hidden when a signer is found | Browser storage, plain |

Web clients put a browser extension (NIP-07) first, all offer NIP-46,
and several call nsec login insecure. On the web the key sits in
browser storage, and that is where both known leaks happened:

- In October 2024 Coracle sent sessions containing private keys to a
  hosted error-reporting service, then removed nsec login.
  https://njump.me/note1qph8k676z7cphw503yeyrhhlyy0jgj97pwcs05kl2r4u0jdwgswshsdeaf
- On 2026-12-10 a malicious note ran script in Primal's web app and
  exposed the keys of users who had pasted an nsec without a PIN; fixed
  in 3.0.133.
  https://github.com/PrimalHQ/primal-web-app/commit/2a5d8935

Kremvax shows posts as text (Markdown with raw HTML turned off) and
runs no code from them, so this way of leaking keys has no counterpart
here.

## 5. Command-line and terminal tools

- **nak**: the key comes from `--sec` or `NOSTR_SECRET_KEY`, as hex,
  nsec, ncryptsec (asks for the password) or a `bunker://` address.
  `nak bunker` runs a NIP-46 signer. https://github.com/fiatjaf/nak
- **algia**: `privatekey` in `~/.config/algia/config.json`; a plain nsec
  by default, or an ncryptsec (password asked, or `$ALGIA_PASSWORD`), or
  a `bunker://` address. https://github.com/mattn/algia
- **noscl**: a plain `privatekey` in `~/.config/nostr/config.json`.
  https://github.com/fiatjaf/noscl
- **nostr-commander-rs**: a plain `secret_key_bech32` in
  `~/.local/share/nostr-commander-rs/credentials.json`.
  https://github.com/8go/nostr-commander-rs
- **nostui** (terminal UI): a `key` in `~/.config/nostui/config.json`,
  nsec or an npub to read only. https://github.com/akiomik/nostui
- **nostr-tool** and **nostril** take the key as a command-line flag.
- **Amethyst's `amy` CLI** lets each account choose keychain, ncryptsec
  or plain storage, and supports `amy login bunker://`.
  https://github.com/vitorpamplona/amethyst/blob/main/cli/README.md

## 6. Signers, and NIP-46 in practice

Signers people use:

- **Amber**: Android, NIP-55 and NIP-46. Since 7.0.0 (2026-12-14) also
  **Amber Desktop**, a NIP-46 signer for Linux (.deb, .rpm, AppImage),
  macOS and Windows, with a required passphrase of at least 12
  characters, a tray icon, and an optional relay of its own at
  `ws://127.0.0.1:7777` so local clients need no public relay.
  https://github.com/greenart7c3/Amber/blob/master/desktop/README.md
- **nsec.app**: a signer in a web page, woken by push messages; its
  README calls cross-device use "unreliable, especially if signer is on
  mobile". https://github.com/nostrband/noauth
- **nsecBunker** looks unmaintained; **Signet** is a maintained
  self-hosted replacement.
  https://github.com/Letdown2491/signet
- **Aegis** (iOS, beta), **Frostr/Igloo** (threshold signing; Linux
  builds), and the NIP-07 extensions **nos2x** (keeps the key
  unencrypted in extension storage), **Alby**, and **nostr-keyx** (OS
  keychain or a YubiKey).

A Linux desktop user can run a signer today without a phone: Amber
Desktop (days old at the time of writing), Amethyst Desktop, or
`nak bunker` in a terminal.

Known problems with NIP-46:

- **It depends on relays.** Sign-in and signing fail when the relays in
  the bunker address are down or slow.
  https://github.com/blinkbitcoin/blink-terminal/pull/66,
  https://github.com/teambtcmap/btcmap.org/issues/1559
- **Clients give up before a person approves.** nostr-tools waits 30
  seconds by default; Amber keeps a request for 10 minutes "since NIP-46
  clients stop waiting long before".
  https://github.com/CodyTseng/jumble/issues/924
- **Implementations get it wrong**: a dropped response subscription, a
  wrong reply kind, requests lost on the wrong relay.
  https://github.com/twenty-eighty/pareto-client/issues/216,
  https://github.com/vitorpamplona/amethyst/pull/4703

NIP-49 (ncryptsec) is supported by Amethyst, Gossip, nak, algia,
Jumble, noStrudel, Flotilla and libraries such as rust-nostr, and not by
Primal or Damus.

### 6.1 NIP-5F: a signer on the same computer

Added 2026-12-23, from reading code and docs; not tried by hand.

With NIP-5F, a program asks a signer app on the same computer to sign,
through a Unix socket at `~/.local/share/nostr/signer.sock` (or
`$NOSTR_SIGNER_SOCKET`). The first time, the signer asks the user which
account to use; after that, the program names the account in each
request. Messages are single lines of JSON.
https://github.com/nostr-protocol/nips/pull/2565

Why it suits Kremvax:

- **No relays.** NIP-46 stops working when its relays do; this doesn't
  use any. Signing works offline while the signer is running and
  unlocked.
- **It was designed for command-line tools** as well as desktop apps, so
  the CLI, and the Emacs client that runs it, could use it too.
- **It is small.** The whole draft is 121 lines.

Who has it (a blank means none was seen):

| App | As the signer | Logs in through one |
|---|---|---|
| Amber Desktop, since 7.0.0 (2026-12-14) | Yes, always on | |
| Amethyst Desktop, since 1.22.0 (2026-12-07) | Yes, off by default | Yes; the button shows only while a signer is running |
| Amethyst's `amy` CLI | Yes, `amy signer` | |
| ngit, since 3.2.0 (2026-11-19) | | Yes, `ngit account login --socket` |
| White Noise for Linux, since 2026.12.21 | | Yes |

Drawbacks:

- **It is a draft.** The proposal has been open since 2026-12-03, and an
  earlier one was closed. ngit has already had to follow one change to
  how logging in works.
- **The signer must be on the same computer.** A signer on a phone still
  needs NIP-46.
- **No Rust library was found.** ngit's client is Rust under the MIT
  license, and could serve as a guide. It leaves out Windows.
  https://github.com/DanConwayDev/ngit-cli/blob/main/src/lib/signer_socket.rs
- **A Flatpak can't reach the socket** unless it is given permission.
  White Noise tells its users to add it themselves.
- **Programs running as the same user can read each other's files**,
  including the secret that tells the signer which program is asking.

Sources:
https://github.com/greenart7c3/Amber/blob/master/desktop/LOCAL_SIGNER.md,
https://github.com/vitorpamplona/amethyst/pull/4983,
https://github.com/vitorpamplona/amethyst/blob/main/cli/README.md,
https://github.com/DanConwayDev/ngit-cli/blob/main/CHANGELOG.md,
https://github.com/marmot-protocol/whitenoise-linux/blob/develop/release-notes/2026.12.21.md

## 7. What rust-nostr 0.45 offers

- **NIP-49**: `nostr::nips::nip49::EncryptedSecretKey`, with `new` and
  `decrypt`; bech32 (`ncryptsec1...`) needs the `nip49` feature, which
  Kremvax doesn't turn on yet.
  https://docs.rs/nostr/0.45.11/nostr/nips/nip49/struct.EncryptedSecretKey.html
- **Signing**: `Keys` signs synchronously (`SignEvent`, used through
  `finalize`); other signers implement `AsyncSignEvent` and are used
  through `finalize_async`. There is no `NostrSigner` trait in 0.45, and
  nostr-sdk's `Client` holds no signer.
  https://docs.rs/nostr/0.45.11/nostr/event/trait.FinalizeEventAsync.html
- **NIP-46**: the `nostr-connect` crate, 0.45.4 (earlier 0.45 releases
  were yanked). `NostrConnect::new(uri, app_keys, timeout, opts)`
  implements the async signing traits; its `signer` module can also run
  a signer, which suits tests.
  https://docs.rs/nostr-connect/0.45.4/nostr_connect/client/struct.NostrConnect.html
- **OS keyring**: `nostr-keyring` is only an alpha (0.45.0-alpha.8) whose
  docs warn the API will change; the `keyring` crate it wraps is the
  stable choice. https://docs.rs/nostr-keyring/0.45.0-alpha.8/nostr_keyring/
- **NIP-55** (`nostr-android-signer`) stops at 0.44 and is Android only.
- **NIP-5F**: nothing found. A client of our own would implement the
  same async signing traits.

In Kremvax, `Kremvax` holds `keys: Keys` and signs in five places, all
already async: `post_thread`, `post_reply`, `delete`, `set_profile`
(`lib.rs`) and `publish_trust_list` (`trust.rs`).

## 8. What each option protects against

| Option | Protects against | Doesn't protect against | Costs |
|---|---|---|---|
| File readable only by its owner (today) | Other users on the machine | Programs running as the user; copies of the file (backups, a lost disk) | None |
| File encrypted under a passphrase (NIP-49) | Copies of the file | Programs running as the user while Kremvax has the key | A prompt at every start; the CLI would ask on every command, or read an environment variable |
| OS keyring (Secret Service on Linux) | A lost disk while logged out | Programs running as the user: the keyring unlocks at login | Missing on some systems; silent failures and prompts (section 2) |
| Remote signer (NIP-46) | Kremvax ever having the key; the signer can ask before each signature | A compromised signer | The signer and its relays must answer before anything is signed; latency; approvals that time out |
| Signer on the same computer (NIP-5F) | Kremvax ever having the key; the signer can ask before each signature | A compromised signer; programs running as the user, which can read the secret Kremvax was given | A signer app must be running and unlocked before anything is signed |

## 9. Proposal

### 9.1 Keep the file as the default

It matches the command-line tools, it is what Notedeck does in
practice, and it is easy to understand: the README and the first-run
screen say where the key is and that it isn't encrypted. That suits an
alpha for people who want to learn how Nostr works.

### 9.2 Step 1: accept an ncryptsec when importing

Small, and useful to people whose client exports an ncryptsec
(Amethyst, noStrudel, Jumble).

- Turn on the `nip49` feature of `nostr`.
- `kremvax init --import`: when the key is an ncryptsec, ask for its
  password at a hidden prompt (from standard input when piped, after
  the key), decrypt, and store the key as today.
- First-run screen: when the pasted text is an ncryptsec, show a
  password field; show the npub once it decrypts.
- Say plainly that Kremvax stores the decrypted key, unencrypted, in
  its file.
- Tests: decrypt with the right password; a wrong password gets its own
  error, which never repeats the input.

### 9.3 Step 2: log in with a remote signer

The answer for people who won't paste their key into a new client.

- **Library.** Replace `keys: Keys` with a signer that is either the
  local key or a `NostrConnect`, and sign through `finalize_async` in
  the five places in section 7. Keep the user's public key in the data
  directory, so reading never needs the signer. Store the bunker
  address and the app's own NIP-46 key in a file readable only by the
  user. Connect only when something needs signing.
- **CLI.** `kremvax init --signer`, reading a `bunker://` address from
  standard input like a key, since the address can carry a secret.
  Each signing command connects again; fine for occasional posts.
- **GUI.** A third choice on the first-run screen, "Use a signer app",
  with a field for the `bunker://` address. A QR code for
  `nostrconnect://`, which phone signers scan, can come later.
- **Waiting.** Signing waits as long as a person might take to approve
  (minutes, not 30 seconds), and says so: "Waiting for your signer to
  approve…".
- **Writing offline.** Today a post is signed when it is written and
  queued for the next sync. With a remote signer, signing needs the
  signer and its relays. Two ways:
  1. Sign when the post is written. If the signer doesn't answer, say
     so and keep the draft. Simple, but no writing offline.
  2. Queue the post unsigned and sign it at the next sync. Keeps
     writing offline, but the outbox changes, and approvals for several
     posts arrive at once.

  Start with the first; it changes less.
- **Relays.** The bunker address names its relays. Amber Desktop's own
  relay listens on `ws://127.0.0.1:7777`, the port Kremvax's
  `local-relay` example and README use, so the two clash on one
  machine: move the example's default port, or document running it on
  another.
- **Tests.** `nostr-connect` can run a signer in the test, beside
  rust-nostr's in-process relay: log in, post, sync, and a signer that
  doesn't answer.
- **NIP-5F** (added 2026-12-23). It needs the same change to the library:
  a signer in place of `keys: Keys`. Once that is in, NIP-5F could come
  beside NIP-46 or before it, depending on what people ask for and
  whether the draft settles. Signing when the post is written would then
  work offline too.

### 9.4 Not now

- **The OS keyring.** On Linux it adds little over a file readable only
  by its owner (section 8), it is missing or locked on some systems,
  and two clients documented trouble with it. rust-nostr's wrapper is
  still alpha.
- **Keeping the key encrypted under a passphrase.** Worth offering
  later, as Gossip does, but the CLI would have to ask on every
  command or read the passphrase from the environment. Decide after
  steps 1 and 2.
- **A "back up my key" view**: showing the nsec (or an ncryptsec) on
  request, so a key made by Kremvax can move to other clients. Small;
  it can come with step 1.

## 10. Changes, if accepted

- **Spec, section 8**: ncryptsec import (step 1); remote signers, and
  that the public key is kept for reading (step 2).
- **kremvax-client**: the `nip49` feature and decryption on import; then
  the signer type, `finalize_async`, and the NIP-46 connection.
- **CLI**: password prompt for an ncryptsec; `init --signer`.
- **GUI**: password field on the first-run screen; then "Use a signer
  app".
- **README**: the answer to "can I use my existing key?" gains the
  ncryptsec and signer options.
