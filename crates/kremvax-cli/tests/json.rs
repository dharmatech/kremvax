//! `kremvax --json`, run as a program against rust-nostr's in-process
//! relay: what a front end such as an Emacs client sees.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use kremvax_client::kremvax_core::{like, reply, thread};
use kremvax_client::store::Store;
use kremvax_client::{GroupName, archive};
use nostr_sdk::prelude::*;
use serde_json::{Value, json};

/// Run `kremvax --home HOME --json ARGS`, with `input` on standard input.
/// Returns the exit code and the one JSON object it printed.
fn kremvax(home: &Path, args: &[&str], input: &str) -> (i32, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .arg("--home")
        .arg(home)
        .arg("--json")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.ends_with('\n') && stdout.lines().count() == 1,
        "one line of JSON from {args:?}: {stdout:?}"
    );
    let value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{args:?} printed {stdout:?}: {e}"));
    assert!(out.stderr.is_empty(), "nothing on standard error");
    (out.status.code().unwrap(), value)
}

/// Run a command that should succeed, and return its JSON.
fn ok(home: &Path, args: &[&str]) -> Value {
    let (code, v) = kremvax(home, args, "");
    assert_eq!(code, 0, "{args:?}: {v}");
    v
}

/// Run a command that should fail, and return its error object.
fn err(home: &Path, args: &[&str], code: i32) -> Value {
    let (got, v) = kremvax(home, args, "");
    assert_eq!(got, code, "{args:?}: {v}");
    v["error"].clone()
}

/// Start a relay. nostr-sdk checks that a port is free, closes it and opens
/// it again, and a program another test is launching just then can hold it
/// for a moment. So try again, each time on a new port.
async fn start_relay() -> MockRelay {
    for _ in 0..4 {
        if let Ok(relay) = MockRelay::run().await {
            return relay;
        }
    }
    MockRelay::run().await.unwrap()
}

// The relay runs on the runtime's worker threads while the test waits on
// each `kremvax` it runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_reads_and_writes_through_json() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");

    // Nothing set up yet: an error a front end can act on.
    let e = err(&alice, &["whoami"], 1);
    assert_eq!(e["kind"], "not_initialized");
    assert!(e["message"].as_str().unwrap().contains("kremvax init"));

    let v = ok(&alice, &["init", "--relay", &url]);
    assert!(v["npub"].as_str().unwrap().starts_with("npub1"));
    assert_eq!(v["relays"], json!([url]));
    let (secret_key_file, config_file) = files_in(&alice);
    assert_eq!(v["secret_key_file"], secret_key_file);
    assert_eq!(v["config_file"], config_file);
    let me = ok(&alice, &["whoami"]);
    assert_eq!(me["npub"], v["npub"]);
    assert_eq!(me["secret_key_file"], secret_key_file);
    assert_eq!(me["config_file"], config_file);
    let features = ok(&alice, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("json")));
    assert!(features.as_array().unwrap().contains(&json!("paths")));
    assert!(features.as_array().unwrap().contains(&json!("replies")));

    assert_eq!(
        ok(&alice, &["subscribe", "test.kremvax"]),
        json!({ "group": "test.kremvax", "changed": true })
    );
    assert_eq!(ok(&alice, &["subscribe", "test.kremvax"])["changed"], false);
    ok(&alice, &["profile", "set", "--name", "alice"]);

    // A new thread: the draft to start from, then the post from a buffer.
    let draft = ok(&alice, &["post", "test.kremvax", "--draft"]);
    assert_eq!(draft["draft"], "Group: test.kremvax\nSubject: \n\n");
    let e = err(&alice, &["post", "test.kremvax"], 2);
    assert_eq!(e["kind"], "usage");
    let (code, posted) = kremvax(
        &alice,
        &["post", "test.kremvax", "--file", "-"],
        "Subject: Hello from Emacs\n\nFirst post.\n",
    );
    assert_eq!(code, 0);
    let thread = posted["id"].as_str().unwrap().to_string();
    assert_eq!(thread.len(), 64);
    assert_eq!(posted["thread"], thread);
    assert_eq!(posted["parent"], Value::Null);
    assert_eq!(posted["group"], "test.kremvax");
    assert_eq!(posted["subject"], "Hello from Emacs");

    let outbox = ok(&alice, &["outbox"]);
    let kinds: Vec<&Value> = outbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["kind"])
        .collect();
    assert!(kinds.contains(&&json!(1111)));
    let sync = ok(&alice, &["sync"]);
    assert!(sync["sent"].as_array().unwrap().contains(&json!(thread)));
    assert_eq!(sync["groups"], json!(["test.kremvax"]));
    assert_eq!(sync["relays"][0]["connected"], true);
    assert_eq!(
        ok(&alice, &["outbox"]),
        json!({ "items": [], "missed": [] })
    );

    // Bob reads it and replies.
    ok(&bob, &["init", "--relay", &url]);
    ok(&bob, &["subscribe", "test.kremvax"]);
    ok(&bob, &["profile", "set", "--name", "bob"]);
    ok(&bob, &["sync"]);
    let groups = ok(&bob, &["groups"]);
    assert_eq!(groups["groups"][0]["group"], "test.kremvax");
    assert_eq!(groups["groups"][0]["unread"], 1);
    let list = ok(&bob, &["threads", "test.kremvax"]);
    assert_eq!(list["subscribed"], true);
    assert_eq!(list["threads"][0]["id"], thread);
    assert_eq!(list["threads"][0]["author"]["name"], "alice");
    assert_eq!(list["threads"][0]["unread"], 1);

    let draft = ok(&bob, &["reply", &thread[..8], "--draft"]);
    assert_eq!(
        draft["draft"],
        "Subject: Hello from Emacs\n\nalice wrote:\n> First post.\n\n"
    );
    let (code, reply) = kremvax(
        &bob,
        &["reply", &thread, "--file", "-"],
        "Subject: Hello from Emacs\n\nWelcome!\n",
    );
    assert_eq!(code, 0, "{reply}");
    assert_eq!(reply["thread"], thread);
    assert_eq!(reply["parent"], thread);
    let reply = reply["id"].as_str().unwrap().to_string();
    ok(&bob, &["sync"]);

    // Alice's sync names bob's reply, and `replies` lists it.
    assert_eq!(ok(&alice, &["sync"])["replies"], json!([reply]));
    let mine = ok(&alice, &["replies"]);
    assert_eq!(mine["mode"], "everyone");
    assert_eq!(mine["replies"][0]["id"], reply);
    assert_eq!(mine["replies"][0]["thread"], thread);
    assert_eq!(mine["replies"][0]["group"], "test.kremvax");
    assert_eq!(mine["replies"][0]["author"]["name"], "bob");
    assert_eq!(mine["replies"][0]["to_your_post"], true);
    assert_eq!(mine["replies"][0]["unread"], true);
    assert_eq!(ok(&bob, &["replies"])["replies"], json!([]));

    // Alice opens the thread: new posts are marked, and then read.
    let shown = ok(&alice, &["show", &thread]);
    assert_eq!(shown["subject"], "Hello from Emacs");
    assert_eq!(shown["mode"], "everyone");
    let posts = shown["posts"].as_array().unwrap();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0]["mine"], true);
    assert_eq!(posts[1]["id"], reply);
    assert_eq!(posts[1]["parent"], thread);
    assert_eq!(posts[1]["author"]["name"], "bob");
    assert_eq!(posts[1]["body"], "Welcome!");
    assert_eq!(posts[1]["unread"], true);
    assert_eq!(
        shown["lines"],
        json!([{ "post": 0, "depth": 0 }, { "post": 1, "depth": 1 }])
    );
    assert_eq!(ok(&alice, &["show", &thread])["posts"][1]["unread"], false);
    assert_eq!(ok(&alice, &["replies"])["replies"][0]["unread"], false);

    // Alice likes it, once; bob sees who does, and she takes it back.
    let liked = ok(&alice, &["like", &reply[..8]]);
    assert_eq!(
        (&liked["id"], &liked["changed"]),
        (&json!(reply), &json!(true))
    );
    assert_eq!(liked["likes"]["count"], 1);
    assert_eq!(liked["likes"]["mine"], true);
    assert_eq!(ok(&alice, &["like", &reply])["changed"], false);
    assert_eq!(err(&alice, &["like", &thread], 1)["kind"], "error");
    ok(&alice, &["sync"]);

    // Bob's sync names the post, and `likes` lists it, as new until he has
    // seen it without --peek.
    let features = ok(&bob, &["version"])["features"].clone();
    assert!(
        features
            .as_array()
            .unwrap()
            .contains(&json!("likes_of_you"))
    );
    assert_eq!(ok(&bob, &["sync"])["likes"], json!([reply]));
    for args in [&["likes", "--peek"][..], &["likes"]] {
        let mine = ok(&bob, args);
        assert_eq!(mine["mode"], "everyone");
        assert_eq!(mine["posts"].as_array().unwrap().len(), 1);
        let post = &mine["posts"][0];
        assert_eq!(post["id"], reply);
        assert_eq!(post["thread"], thread);
        assert_eq!(post["group"], "test.kremvax");
        assert_eq!(post["subject"], "Hello from Emacs");
        assert_eq!(post["excerpt"], "Welcome!");
        assert_eq!(post["new"], 1);
        assert_eq!(post["new_people"][0]["name"], "alice");
        assert_eq!(post["likes"]["people"][0]["name"], "alice");
        assert!(post["liked_at"].as_u64() >= post["created_at"].as_u64());
    }
    assert_eq!(ok(&bob, &["likes"])["posts"][0]["new"], 0);
    assert_eq!(ok(&bob, &["sync"])["likes"], json!([]));
    assert_eq!(ok(&alice, &["likes"])["posts"], json!([]));
    assert_eq!(err(&bob, &["likes", &reply], 2)["kind"], "usage");
    let likes = ok(&bob, &["show", &thread])["posts"][1]["likes"].clone();
    assert_eq!(
        (&likes["count"], &likes["mine"]),
        (&json!(1), &json!(false))
    );
    assert_eq!(likes["people"][0]["name"], "alice");
    let unliked = ok(&alice, &["unlike", &reply]);
    assert_eq!(
        (&unliked["changed"], &unliked["likes"]["count"]),
        (&json!(true), &json!(0))
    );
    ok(&alice, &["sync"]);
    ok(&bob, &["sync"]);
    let shown = ok(&bob, &["show", &thread]);
    assert_eq!(shown["posts"][1]["likes"]["count"], 0);

    // Trust bob by his post, and change settings.
    let trusted = ok(&alice, &["trust", &reply]);
    assert_eq!(trusted["changed"], true);
    assert_eq!(trusted["person"]["name"], "bob");
    assert_eq!(trusted["person"]["trusted"], true);
    assert_eq!(trusted["namesakes"], json!([]));
    let list = ok(&alice, &["trusted"]);
    assert_eq!(list["trusted"][0]["person"]["name"], "bob");
    assert_eq!(list["depth"], 2);
    assert_eq!(
        ok(&alice, &["reading-mode", "collapse"]),
        json!({ "mode": "collapse", "changed": true })
    );
    assert_eq!(
        ok(&alice, &["trust-depth"]),
        json!({ "depth": 2, "max": 3, "changed": false })
    );
    let muted = ok(&alice, &["mute", "thread", &thread]);
    assert_eq!(muted["thread"]["subject"], "Hello from Emacs");
    assert_eq!(
        ok(&alice, &["threads", "test.kremvax"])["threads"][0]["muted"],
        "thread"
    );
    assert_eq!(ok(&alice, &["muted"])["threads"][0]["id"], thread);

    // Errors.
    let e = err(&alice, &["show", "deadbeefdeadbeef"], 1);
    assert_eq!(e["kind"], "not_found");
    assert_eq!(e["id"], "deadbeefdeadbeef");
    assert_eq!(err(&alice, &["threads"], 2)["kind"], "usage");
    assert_eq!(err(&alice, &["delete", &thread], 2)["kind"], "usage");
    assert_eq!(
        err(&alice, &["delete", &reply, "--yes"], 1)["kind"],
        "not_your_post"
    );
    let deleted = ok(&alice, &["delete", &thread, "--yes"]);
    assert_eq!(deleted["id"], thread);
    assert_eq!(deleted["request"].as_str().unwrap().len(), 64);
}

#[test]
fn text_output_is_unchanged_without_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let out = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .arg("--home")
        .arg(&home)
        .args(["init", "--relay", "ws://127.0.0.1:9"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("Created a new identity."));

    let out = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .arg("--home")
        .arg(&home)
        .args(["show", "deadbeefdeadbeef"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "kremvax: no post deadbeefdeadbeef in the local store\n"
    );
}

/// Where `init` keeps the secret key and the config under `home`, as the
/// strings the JSON gives.
fn files_in(home: &Path) -> (String, String) {
    let key = home.join("data").join("secret.key");
    let config = home.join("config.toml");
    (
        key.to_str().unwrap().to_string(),
        config.to_str().unwrap().to_string(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_learns_where_the_files_are() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();

    // `init --import` says where it put the key it was given.
    let carol = dir.path().join("carol");
    let keys = Keys::generate();
    let Ok(nsec) = keys.secret_key().to_bech32();
    let Ok(npub) = keys.public_key().to_bech32();
    let (code, v) = kremvax(&carol, &["init", "--import", "--relay", &url], &nsec);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["npub"], npub);
    let (secret_key_file, config_file) = files_in(&carol);
    assert_eq!(v["secret_key_file"], secret_key_file);
    assert_eq!(v["config_file"], config_file);
    assert_eq!(
        std::fs::read_to_string(&secret_key_file).unwrap().trim(),
        nsec
    );

    // A relative home still gives absolute paths: a front end may not know
    // where `kremvax` ran. The working folder is the real one, without
    // symlinks (macOS keeps temporary files under one).
    let out = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .current_dir(dir.path())
        .args(["--home", "dave", "--json", "init", "--relay", &url])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let (secret_key_file, config_file) = files_in(&dir.path().canonicalize().unwrap().join("dave"));
    assert_eq!(v["secret_key_file"], secret_key_file);
    assert_eq!(v["config_file"], config_file);
}

/// A relay that was down when a post was sent to another is in `outbox`
/// until it has the post.
#[tokio::test(flavor = "multi_thread")]
async fn outbox_names_the_relays_that_missed_something() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    // A port nothing listens on, yet.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let down = format!("ws://127.0.0.1:{port}");
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    ok(&alice, &["init", "--relay", &url, "--relay", &down]);
    ok(&alice, &["profile", "set", "--name", "alice"]);

    let sync = ok(&alice, &["sync"]);
    assert_eq!(sync["sent"].as_array().unwrap().len(), 1);
    assert_eq!(sync["relays"][1]["connected"], false);
    assert_eq!(
        ok(&alice, &["outbox"]),
        json!({
            "items": [],
            "missed": [{ "relay": down, "items": 1, "last_error": null }],
        })
    );

    let late = LocalRelay::builder().port(port).build();
    late.run().await.unwrap();
    assert_eq!(ok(&alice, &["sync"])["relays"][1]["accepted"], 1);
    assert_eq!(ok(&alice, &["outbox"])["missed"], json!([]));
}

/// Run `kremvax` without `--json`, and return what it printed.
fn text(home: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .arg("--home")
        .arg(home)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// `body` with each of `older_quotes` replaced, counting characters as
/// Emacs does.
fn without_older_quotes(post: &Value) -> String {
    let mut body: Vec<char> = post["body"].as_str().unwrap().chars().collect();
    for quote in post["older_quotes"].as_array().unwrap().iter().rev() {
        let place = |end: &str| quote[end].as_u64().unwrap() as usize;
        body.splice(place("start")..place("end"), "[older]".chars());
    }
    body.into_iter().collect()
}

/// What a front end needs to show a thread as a tree over one post, fold
/// older quotes and complete names.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_reads_one_post_at_a_time() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let [kay, nooga] = ["kay", "nooga"].map(|who| dir.path().join(who));
    for (home, display, name) in [(&kay, "Alan Kay", "alankay"), (&nooga, "", "nooga")] {
        ok(home, &["init", "--relay", &url]);
        ok(home, &["subscribe", "test.kremvax"]);
        let names = ["--display-name", display, "--name", name];
        ok(home, &[&["profile", "set"][..], &names].concat());
        ok(home, &["sync"]);
    }
    let features = ok(&kay, &["version"])["features"].clone();
    for feature in [
        "older_quotes",
        "read_marks",
        "excerpts",
        "mentionable",
        "new_posts",
    ] {
        assert!(features.as_array().unwrap().contains(&json!(feature)));
    }
    let npub = |home: &Path| ok(home, &["whoami"])["npub"].as_str().unwrap().to_string();

    // nooga's post starts with an é, one character in two bytes. Each post
    // answers the one before, so that their order doesn't depend on the
    // clock, and the first replies quote everything, as a draft does.
    let write = |home: &Path, args: &[&str], draft: &str| {
        let (code, posted) = kremvax(home, &[args, &["--file", "-"]].concat(), draft);
        assert_eq!(code, 0, "{posted}");
        ok(home, &["sync"]);
        posted["id"].as_str().unwrap().to_string()
    };
    let answer = |home: &Path, to: &str, words: &str| {
        ok(home, &["sync"]);
        let draft = ok(home, &["reply", to, "--draft"]);
        let draft = draft["draft"].as_str().unwrap();
        write(home, &["reply", to], &format!("{draft}{words}\n"))
    };
    let first = write(
        &nooga,
        &["post", "test.kremvax"],
        "Subject: Terminals\n\nédition 1978.\nAmber.\nHeavy.\nLoud.\n",
    );
    let second = answer(&kay, &first, "Mine was *green*.");
    ok(&kay, &["show", &first]);
    let words = format!("Lucky you, nostr:{}!", npub(&kay));
    let third = answer(&nooga, &second, &words);
    let fourth = write(
        &nooga,
        &["reply", &third],
        "Subject: Green screens (was: Terminals)\n\nWhy green?\n",
    );

    // Kay's sync says how many posts there are to read, and doesn't count
    // nooga's like among them.
    ok(&nooga, &["like", &second]);
    ok(&nooga, &["sync"]);
    let sync = ok(&kay, &["sync"]);
    assert_eq!(
        (&sync["new_posts"], &sync["relays"][0]["new"]),
        (&json!(2), &json!(3))
    );
    assert_eq!(ok(&kay, &["sync"])["new_posts"], 0);

    // Looking marks nothing read, in JSON or in text.
    let unread = |args: &[&str]| -> Vec<bool> {
        let shown = ok(&kay, args);
        let posts = shown["posts"].as_array().unwrap().iter();
        posts.map(|p| p["unread"].as_bool().unwrap()).collect()
    };
    let peek = ["show", first.as_str(), "--peek"];
    assert_eq!(unread(&peek), [false, false, true, true]);
    assert!(text(&kay, &peek).contains("4 posts, 2 new\n"));
    assert_eq!(unread(&peek), [false, false, true, true]);

    // What each post's line in a tree says, and which quotes to fold.
    let shown = ok(&kay, &peek);
    let posts = shown["posts"].as_array().unwrap();
    let of = |field: &str| -> Vec<Value> { posts.iter().map(|p| p[field].clone()).collect() };
    assert_eq!(
        of("excerpt"),
        [
            json!("édition 1978. Amber. Heavy. Loud."),
            json!("Mine was green."),
            json!("Lucky you, @Alan Kay!"),
            json!("Why green?"),
        ]
    );
    assert_eq!(
        of("new_subject"),
        [
            json!(null),
            json!(null),
            json!(null),
            json!("Green screens")
        ]
    );
    assert_eq!(posts[3]["subject"], "Green screens (was: Terminals)");
    assert_eq!(posts[1]["older_quotes"], json!([]), "what it answers stays");
    assert_eq!(
        without_older_quotes(&posts[2]),
        format!("Alan Kay wrote:\n> nooga wrote:[older]\n>\n> Mine was *green*.\n\n{words}")
    );

    // One post read, by a short id, and then again with another.
    let marked = ok(&kay, &["mark-read", &fourth[..8]]);
    assert_eq!(marked, json!({ "posts": [fourth], "changed": true }));
    assert_eq!(unread(&peek), [false, false, true, false]);
    assert_eq!(ok(&kay, &["groups"])["groups"][0]["unread"], 1);
    assert_eq!(ok(&kay, &["mark-read", &fourth, &fourth])["changed"], false);
    // A mistake in one of them marks none.
    let e = err(&kay, &["mark-read", &third, "deadbeefdeadbeef"], 1);
    assert_eq!(e["kind"], "not_found");
    let e = err(&kay, &["mark-read", &third, &"ab".repeat(32)], 1);
    assert_eq!(e["kind"], "not_found");
    assert_eq!(err(&kay, &["mark-read"], 2)["kind"], "usage");
    assert_eq!(
        err(&kay, &["mark-read", &third, "--all"], 2)["kind"],
        "usage"
    );
    assert_eq!(unread(&peek), [false, false, true, false]);
    assert_eq!(
        text(&kay, &["mark-read", &third, &fourth]),
        "Marked 1 post read. You had already read the rest.\n"
    );
    assert_eq!(
        text(&kay, &["mark-read", &third]),
        "You had already read it.\n"
    );
    assert_eq!(ok(&kay, &["groups"])["groups"][0]["unread"], 0);

    // Whom nooga can mention by name: nobody yet, and then Kay.
    assert_eq!(ok(&nooga, &["mentionable"]), json!({ "people": [] }));
    assert!(text(&nooga, &["mentionable"]).starts_with("Nobody yet."));
    ok(&nooga, &["trust", &npub(&kay)]);
    let people = ok(&nooga, &["mentionable"])["people"].clone();
    assert_eq!(people.as_array().unwrap().len(), 1);
    assert_eq!(people[0]["names"], json!(["Alan Kay", "alankay"]));
    assert_eq!(people[0]["write"], "@alankay");
    assert_eq!(people[0]["person"]["npub"], npub(&kay));
    assert_eq!(people[0]["person"]["trusted"], true);
    assert_eq!(
        text(&nooga, &["mentionable"]),
        "What to write in a post to mention someone you trust:\n\n  Alan Kay ✓  @alankay\n"
    );

    // In text, a sync says how many there are to read.
    answer(&nooga, &first, "One more.");
    answer(&nooga, &first, "And another.");
    assert!(text(&kay, &["sync"]).contains("\n2 new posts to read.\n"));
    assert!(!text(&kay, &["sync"]).contains("to read"));
    // Plain `show` still marks all of it read.
    assert_eq!(unread(&["show", &first]).iter().filter(|u| **u).count(), 2);
    assert!(!unread(&peek).contains(&true));
}

/// One-word groups are other Nostr clients' hashtags: Browse leaves them
/// out, and new threads don't go there.
#[tokio::test(flavor = "multi_thread")]
async fn one_word_groups_are_not_in_browse_nor_for_new_threads() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let hashtag = [["I", "#siamstr"], ["K", "#"], ["t", "siamstr"]].map(|t| Tag::parse(t).unwrap());
    let theirs = EventBuilder::new(Kind::Comment, "Good morning #siamstr")
        .tags(hashtag)
        .finalize(&Keys::generate())
        .unwrap();
    relay.add_event(theirs.clone()).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    ok(&alice, &["init", "--relay", &url]);

    // Refused before anything is written, and when the draft names one.
    for args in [
        &["post", "emacs", "--draft"][..],
        &["post", "emacs", "--file", "-"],
    ] {
        let e = err(&alice, args, 1);
        assert_eq!(e["kind"], "draft");
        let message = e["message"].as_str().unwrap();
        assert!(message.contains("\"emacs\" is a top-level name"));
        assert!(message.contains("such as comp.editors.emacs"));
    }
    let draft = "Group: emacs\nSubject: Hi\n\nBody\n";
    let (code, v) = kremvax(&alice, &["post", "--file", "-"], draft);
    assert_eq!((code, &v["error"]["kind"]), (1, &json!("draft")));

    let v = ok(&alice, &["browse", "--scan"]);
    assert_eq!(v["scan"]["prefixes"], json!([]));
    assert_eq!(v["scan"]["relays"][0]["received"], 1);
    assert_eq!(v["scan"]["relays"][0]["new"], 0);
    assert_eq!(v["groups"], json!([]));
    assert_eq!(v["other_clients"], json!([]), "still there, always empty");
    assert_eq!(err(&alice, &["browse", "--other"], 2)["kind"], "usage");

    // Followed by name, it can be read, and is still not in Browse.
    ok(&alice, &["subscribe", "siamstr"]);
    ok(&alice, &["sync"]);
    let threads = ok(&alice, &["threads", "siamstr"]);
    assert_eq!(threads["threads"][0]["id"], theirs.id.to_hex());
    let v = ok(&alice, &["browse"]);
    assert_eq!(
        (&v["groups"], &v["subscribed"]),
        (&json!([]), &json!(["siamstr"]))
    );
}

/// `--traffic` adds what a sync or a scan took, and `traffic` what was kept
/// of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_sees_what_kremvax_asks_of_relays() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    ok(&home, &["subscribe", "test.kremvax"]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("traffic")));

    // Without the flag nothing is added, and nothing is kept.
    let plain = ok(&home, &["sync"]);
    assert!(plain.get("took_ms").is_none());
    assert!(plain["relays"][0].get("traffic").is_none());
    let none = ok(&home, &["traffic"]);
    assert_eq!(none["kept_since"], Value::Null);
    assert_eq!(none["relays"], json!([]));
    assert!(text(&home, &["traffic"]).contains("`kremvax traffic on`"));

    let on = ok(&home, &["traffic", "on"]);
    assert!(on["kept_since"].as_u64().is_some());
    assert_eq!(on["changed"], true);
    assert_eq!(ok(&home, &["traffic", "on"])["changed"], false);

    let (code, _) = kremvax(
        &home,
        &["post", "test.kremvax", "--file", "-"],
        "Subject: Hi\n\nHello.\n",
    );
    assert_eq!(code, 0);
    let sync = ok(&home, &["sync", "--traffic"]);
    assert!(sync["took_ms"].as_u64() >= sync["connecting_ms"].as_u64());
    let traffic = &sync["relays"][0]["traffic"];
    assert_eq!(traffic["connections"], 1);
    assert_eq!(traffic["unanswered"], 0);
    assert_eq!(traffic["sent"]["items"], 1);
    assert_eq!(traffic["sent"]["refused"], 0);
    // All is as it was but for the post just sent, which comes back, as a
    // post and as a thread, and is no news.
    let asked = traffic["asked"].as_array().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["kind"], "short_check");
    assert_eq!(asked[0]["questions"], 8);
    assert_eq!(
        (&asked[0]["items"], &asked[0]["new"]),
        (&json!(2), &json!(0))
    );
    let sum = |field: &str| -> u64 { asked.iter().map(|a| a[field].as_u64().unwrap()).sum() };
    assert_eq!(traffic["questions"], sum("questions"));
    for field in ["bytes_up", "bytes_down"] {
        let sent = traffic["sent"][field].as_u64().unwrap();
        assert!(sent > 0);
        assert_eq!(traffic[field], sum(field) + sent, "{field}");
    }

    let e = err(&home, &["browse", "--traffic"], 2);
    assert_eq!(e["kind"], "usage");
    let scan = ok(&home, &["browse", "--scan", "--traffic"])["scan"].clone();
    assert!(scan["took_ms"].as_u64().is_some());
    let kinds: Vec<&Value> = scan["relays"][0]["traffic"]["asked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["kind"])
        .collect();
    assert_eq!(kinds, ["under_name", "every_group"]);

    // Both were kept. By the day, as an hour can end in between.
    let kept = ok(&home, &["traffic", "--daily"]);
    assert_eq!(kept["step"], "day");
    assert_eq!(kept["relays"][0]["relay"], url);
    let total = &kept["relays"][0]["total"];
    assert_eq!((&total["syncs"], &total["scans"]), (&json!(1), &json!(1)));
    assert_eq!(total["connections"], 2);
    assert_eq!(total["sent"], traffic["sent"]);
    let table = text(&home, &["traffic", "--daily"]);
    assert!(table.contains("every group"), "{table}");
    let once = text(&home, &["sync", "--traffic"]);
    assert!(
        once.contains(&format!("Traffic with {url}: 1 connection, ")),
        "{once}"
    );

    assert_eq!(ok(&home, &["traffic", "off"])["kept_since"], Value::Null);
    assert_eq!(ok(&home, &["traffic", "clear"])["changed"], true);
    assert_eq!(ok(&home, &["traffic"])["relays"], json!([]));
    assert_eq!(err(&home, &["traffic", "sometimes"], 2)["kind"], "usage");
}

/// A group with more threads than come at first: `threads` says so, and
/// `--older` fetches the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_asks_for_older_threads() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let author = Keys::generate();
    let group = GroupName::parse("test.kremvax").unwrap();
    let now = Timestamp::now().as_secs();
    for day in 1..=120 {
        let post = thread(&group, &format!("Day {day}"), "x")
            .custom_created_at(Timestamp::from(now - day * 24 * 60 * 60));
        let post = post.finalize(&author).unwrap();
        relay.add_event(post).await.unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(
        features
            .as_array()
            .unwrap()
            .contains(&json!("older_threads"))
    );
    ok(&home, &["subscribe", "test.kremvax"]);
    let count = |list: &Value| list["threads"].as_array().unwrap().len();
    let hint = "There may be older threads. Get more with `kremvax threads test.kremvax --older`.";

    let list = ok(&home, &["threads", "test.kremvax"]);
    assert_eq!((count(&list), &list["may_have_older"]), (0, &json!(false)));
    ok(&home, &["sync"]);
    let list = ok(&home, &["threads", "test.kremvax"]);
    assert_eq!((count(&list), &list["may_have_older"]), (100, &json!(true)));
    assert_eq!(list["older"], Value::Null);
    let shown = text(&home, &["threads", "test.kremvax"]);
    assert!(shown.trim_end().ends_with(hint), "{shown}");

    let list = ok(&home, &["threads", "test.kremvax", "--older"]);
    assert_eq!(
        (count(&list), &list["may_have_older"]),
        (120, &json!(false))
    );
    assert_eq!(list["older"]["threads"], 20);
    assert_eq!(list["older"]["relays"][0]["url"], url);
    assert_eq!(list["older"]["relays"][0]["problems"], json!([]));
    let shown = text(&home, &["threads", "test.kremvax", "--older"]);
    let none = "Your relays have no older threads in test.kremvax.\n";
    assert!(shown.starts_with(none), "{shown}");
    assert!(!shown.contains(hint), "{shown}");

    relay.shutdown();
    let e = err(&home, &["threads", "test.kremvax", "--older"], 1);
    assert_eq!(e["relays"][0]["connected"], false);
}

/// A sync says how long each relay took, and with `--verbose`, each
/// question. Into a file or another program, it draws nothing in place.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_says_what_took_how_long() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    ok(&alice, &["init", "--relay", &url]);
    ok(&alice, &["subscribe", "test.kremvax"]);
    ok(&alice, &["profile", "set", "--name", "alice"]);

    let log = text(&alice, &["sync", "--verbose"]);
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines[0].starts_with("kremvax ") && lines[0].ends_with(", 1 relay, 1 group"));
    let words = |line: &str| -> Vec<String> { line.split_whitespace().map(Into::into).collect() };
    assert_eq!(
        words(lines[2]),
        ["AT", "RELAY", "ASKED", "FOR", "GROUP", "ITEMS", "SECONDS"]
    );
    assert_eq!(words(lines[3])[1..3], [&url, "(connected)"]);
    assert_eq!(words(lines[4])[1..4], [&url, "(item", "sent)"]);
    // First the check, and then what is due, which is everything.
    let checked = lines.iter().filter(|l| l.contains("  check: "));
    assert_eq!(checked.count(), 8);
    assert_eq!(
        words(lines[13])[1..6],
        [&url, "new", "threads", "test.kremvax", "0"]
    );
    let of_relay = |said: &str| -> String {
        let line = said.lines().rfind(|l| l.starts_with(&url));
        line.unwrap().to_string()
    };
    assert!(of_relay(&log).ends_with(" s, whole sync"));

    // Then the same summary as without.
    for args in [&["sync", "--verbose"][..], &["sync"]] {
        let said = text(&alice, args);
        assert!(!said.contains('\u{1b}'));
        let summary = said.lines().rev().take(2).collect::<Vec<_>>();
        assert!(summary[1].starts_with(&format!("{url}: 0 new, 1 already here, ")));
        assert!(summary[1].ends_with(" s"), "nothing was due");
        assert!(summary[0].starts_with("It took "));
    }
    // The long report ends with that line already.
    let said = text(&alice, &["sync", "--traffic"]);
    assert_eq!(said.matches("It took ").count(), 1);

    let e = err(&alice, &["sync", "--verbose"], 2);
    assert_eq!(e["kind"], "usage");
}

/// A post that came too late for the short checks comes once a day, or when
/// the user asks about everything.
#[tokio::test(flavor = "multi_thread")]
async fn a_whole_sync_finds_what_came_late() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("whole_sync")));
    for group in ["test.kremvax", "comp.lang.lisp"] {
        ok(&home, &["subscribe", group]);
    }
    let full = |sync: &Value| {
        let relay = &sync["relays"][0];
        (
            relay["asked_in_full"].clone(),
            relay["only_in_full"].clone(),
        )
    };
    assert_eq!(full(&ok(&home, &["sync"])), (json!(2), json!(0)));

    let late = thread(&GroupName::parse("test.kremvax").unwrap(), "Late", "x");
    let hour_ago = Timestamp::from(Timestamp::now().as_secs() - 60 * 60);
    let late = late.custom_created_at(hour_ago);
    let late = late.finalize(&Keys::generate()).unwrap();
    relay.add_event(late).await.unwrap();
    let sync = ok(&home, &["sync"]);
    assert_eq!(full(&sync), (json!(0), json!(0)));
    assert_eq!(sync["new_posts"], 0);
    let said = text(&home, &["sync", "--whole"]);
    assert!(said.contains(" s, whole sync\n  1 item came only with the whole sync\n"));
    assert!(said.contains("\n1 new post to read.\n"), "{said}");

    // In a scan there is no such thing.
    let scan = ok(&home, &["browse", "--scan"]);
    assert!(scan["scan"]["relays"][0].get("asked_in_full").is_none());
    assert_eq!(err(&home, &["browse", "--whole"], 2)["kind"], "usage");
}

/// Without `--json`, what is written goes to the relays at once, and only
/// that: no relay is asked anything. So others find it with their next check.
/// A front end syncs when it sees fit, so with `--json` it waits for that.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_is_sent_at_once() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let dir = tempfile::tempdir().unwrap();
    let [kay, nooga] = ["kay", "nooga"].map(|name| dir.path().join(name));
    for home in [&kay, &nooga] {
        ok(home, &["init", "--relay", &url]);
        ok(home, &["subscribe", "test.kremvax"]);
        ok(home, &["sync"]);
    }
    let waiting = |home: &Path| ok(home, &["outbox"])["items"].as_array().unwrap().len();
    let sent = "\nSent to your relay.\n";
    let draft = dir.path().join("draft");
    std::fs::write(&draft, "Subject: Hi\n\nHello.\n").unwrap();
    let post = ["post", "test.kremvax", "--file", draft.to_str().unwrap()];

    ok(&kay, &["traffic", "on"]);
    let said = text(&kay, &post);
    assert!(
        said.starts_with("Posted ") && said.ends_with(sent),
        "{said}"
    );
    assert_eq!(waiting(&kay), 0);
    let total = &ok(&kay, &["traffic", "--daily"])["relays"][0]["total"];
    assert_eq!(
        (&total["questions"], &total["syncs"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(total["sent"]["items"], 1);

    ok(&nooga, &["sync"]);
    let id = ok(&nooga, &["threads", "test.kremvax"])["threads"][0]["id"].clone();
    let id = id.as_str().unwrap();
    for args in [
        &["like", id][..],
        &["unlike", id],
        &["trust", id],
        &["untrust", id],
        &["profile", "set", "--name", "nooga"],
    ] {
        let said = text(&nooga, args);
        assert!(said.ends_with(sent), "{args:?}: {said}");
        assert_eq!(waiting(&nooga), 0);
    }
    // Nothing changed, so there is nothing to send.
    assert!(!text(&nooga, &["untrust", id]).contains("Sent"));
    assert!(text(&kay, &["delete", id, "--yes"]).ends_with(sent));

    // Another text: the same one in the same second would be the same post.
    std::fs::write(&draft, "Subject: Again\n\nHello again.\n").unwrap();
    let (code, _) = kremvax(&kay, &post, "");
    assert_eq!((code, waiting(&kay)), (0, 1));
    let said = text(&kay, &["profile", "set", "--name", "kay"]);
    assert!(
        said.ends_with("\nSent to your relay, with 1 item that waited.\n"),
        "{said}"
    );

    // With no relay in reach, it waits for the next sync, as ever.
    relay.shutdown();
    let said = text(&kay, &post);
    let (_, rest) = said.split_once('\n').unwrap();
    let waits = "Not sent yet. It goes out at the next `kremvax sync`:\n";
    assert!(
        rest.starts_with(&format!("{waits}  {url}: could not connect: ")),
        "{said}"
    );
    assert_eq!(waiting(&kay), 1);
}

/// `posts` lists what is stored here in one list, and asks no relay.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_lists_posts_from_many_threads() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let [ggxx, rms, copy] = [(); 3].map(|_| Keys::generate());
    let now = Timestamp::now().as_secs();
    let sign = |builder: EventBuilder, keys: &Keys, hours_ago: u64| {
        let at = Timestamp::from(now - hours_ago * 60 * 60);
        builder.custom_created_at(at).finalize(keys).unwrap()
    };
    let group = |name: &str| GroupName::parse(name).unwrap();
    for (keys, name) in [(&ggxx, "ggxx"), (&rms, "rms"), (&copy, "RMS")] {
        let profile = Metadata::new().name(name).as_json();
        let profile = EventBuilder::new(Kind::Metadata, profile);
        relay.add_event(sign(profile, keys, 90)).await.unwrap();
    }
    let t = thread(&group("test.kremvax"), "Editors", "Which one?");
    let t = sign(t, &ggxx, 80);
    let answer = |to: &Event, body: &str| reply(&t, to, body, None, None).unwrap();
    let r1 = sign(answer(&t, "Emacs."), &rms, 70);
    let r2 = sign(answer(&t, "Mine."), &copy, 60);
    let lisp = thread(&group("comp.lang.lisp"), "Macros", "Why *not*?");
    let lisp = sign(lisp, &ggxx, 2);
    for event in [&t, &r1, &r2, &lisp] {
        relay.add_event(event.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("posts")));
    let nothing = text(&home, &["posts"]);
    assert!(nothing.starts_with("No posts in the groups you follow.\nYou don't follow any"));
    ok(&home, &["subscribe", "test.kremvax"]);
    ok(&home, &["sync"]);
    ok(&home, &["browse", "comp", "--scan"]);
    let npub = ok(&home, &["whoami"])["npub"].as_str().unwrap().to_string();
    // ggxx answers Alice's post, and mentions her.
    let (code, mine) = kremvax(
        &home,
        &["reply", &r1.id.to_hex(), "--file", "-"],
        "Subject: Editors\n\nVi.\n",
    );
    assert_eq!(code, 0, "{mine}");
    let mine = mine["id"].as_str().unwrap().to_string();
    ok(&home, &["sync"]);
    let vi = relay_event(&relay, &mine).await;
    let body = format!("Ask nostr:{npub}.\n\nAgain.");
    let r3 = sign(answer(&vi, &body), &ggxx, 0);
    relay.add_event(r3.clone()).await.unwrap();
    ok(&home, &["sync"]);
    // From here on, everything comes from the local store.
    relay.shutdown();

    let id = |e: &Event| json!(e.id.to_hex());
    let ids = |args: &[&str]| -> Vec<Value> {
        let list = ok(&home, &[&["posts"][..], args].concat());
        let posts = list["posts"].as_array().unwrap().iter();
        posts.map(|p| p["id"].clone()).collect()
    };
    let sorted = |mut ids: Vec<Value>| {
        ids.sort_by_key(|id| id.as_str().unwrap().to_string());
        ids
    };
    // ggxx's answer may be of the same second as Alice's post.
    let listed = ids(&[]);
    assert_eq!(listed.len(), 5);
    assert_eq!(
        sorted(listed[..2].to_vec()),
        sorted(vec![json!(mine), id(&r3)])
    );
    assert_eq!(listed[2..], [id(&r2), id(&r1), id(&t)]);

    // A group Alice doesn't follow, and the branch above it.
    assert_eq!(ids(&["comp.lang.lisp"]), [id(&lisp)]);
    assert_eq!(ids(&["comp"]), [id(&lisp)]);
    assert_eq!(ids(&["rec"]), [] as [Value; 0]);

    // By name, by key, by post, and Alice herself.
    // That is in every group, unless she names one.
    let by_ggxx = [id(&r3), id(&lisp), id(&t)];
    assert_eq!(ids(&["--by", "ggxx"]), by_ggxx);
    assert_eq!(ids(&["--by", &t.id.to_hex()[..8]]), by_ggxx);
    assert_eq!(ids(&["test", "--by", "ggxx"]), [id(&r3), id(&t)]);
    for me in ["me", "Me", &npub] {
        assert_eq!(ids(&["--by", me]), [json!(mine)]);
    }
    assert_eq!(ids(&["--others"]), [id(&r3), id(&r2), id(&r1), id(&t)]);
    assert_eq!(ids(&["--others", "comp"]), [id(&lisp)]);
    let e = err(&home, &["posts", "--by", "rms"], 1);
    assert_eq!(e["kind"], "several_people");
    assert_eq!(e["npubs"].as_array().unwrap().len(), 2);
    let e = err(&home, &["posts", "--by", "nobody here"], 1);
    assert_eq!(e["kind"], "not_a_person");

    // How many, since when, and not read yet.
    let list = ok(&home, &["posts", "--count", "1", "--by=ggxx"]);
    assert_eq!(list["posts"].as_array().unwrap().len(), 1);
    assert_eq!((&list["total"], &list["unread"]), (&json!(3), &json!(3)));
    assert_eq!(ids(&["--days", "1"]).len(), 2);
    assert_eq!(ids(&["--days", "3"])[2..], [id(&r2), id(&r1)]);
    ok(&home, &["mark-read", &r2.id.to_hex()]);
    assert_eq!(ids(&["--new"]), [id(&r3), id(&r1), id(&t)]);
    assert_eq!(ids(&["--new", "comp", "--by", "ggxx"]), [id(&lisp)]);
    assert_eq!(ids(&["--new"]).len(), 3, "listing marks nothing read");
    // The new ones are counted among them all, not only among those listed.
    let list = ok(&home, &["posts", "--others", "--count", "1"]);
    assert_eq!((&list["total"], &list["unread"]), (&json!(4), &json!(3)));
    let said = text(&home, &["posts", "--others", "--count", "1"]);
    let first = "Posts by others in the groups you follow: the latest 1 of 4, 3 new\n";
    assert!(said.starts_with(first), "{said}");
    for args in [
        &["--count", "0"][..],
        &["--count", "many"],
        &["--days", "0"],
        &["--count"],
        &["comp", "rec"],
        &["--threads"],
        &["--others", "--by", "ggxx"],
    ] {
        let e = err(&home, &[&["posts"][..], args].concat(), 2);
        assert_eq!(e["kind"], "usage", "{args:?}");
    }

    // A row is a row of `replies`, and more.
    let list = ok(&home, &["posts", "--by", "ggxx", "--count", "1"]);
    let row = list["posts"][0].as_object().unwrap().clone();
    let replies = ok(&home, &["replies"]);
    assert_eq!(replies["replies"].as_array().unwrap().len(), 1);
    let reply = replies["replies"][0].as_object().unwrap();
    for (field, value) in reply {
        assert_eq!(row.get(field), Some(value), "{field}");
    }
    let mut more: Vec<&str> = row.keys().map(String::as_str).collect();
    more.retain(|field| !reply.contains_key(*field));
    more.sort_unstable();
    assert_eq!(more, ["body", "excerpt", "mentions", "muted"]);
    assert_eq!(reply["to_your_post"], true);
    assert_eq!(reply["mentions_you"], true);
    let short = kremvax_client::view::short_npub(&PublicKey::parse(&npub).unwrap());
    assert_eq!(row["excerpt"], format!("Ask @{short}. Again."));
    assert_eq!((&row["body"], &row["mentions"]), (&json!(null), &json!([])));
    let list = ok(&home, &["posts", "--by", "ggxx", "--count", "1", "--full"]);
    let row = &list["posts"][0];
    assert_eq!(row["body"], body);
    assert_eq!(row["mentions"][0]["person"]["npub"], npub);
    assert_eq!(
        (&row["mentions"][0]["start"], &row["mentions"][0]["end"]),
        (&json!(4), &json!(4 + "nostr:".len() + npub.len()))
    );

    // What is left out is counted.
    let counts = |args: &[&str]| -> Vec<u64> {
        let list = ok(&home, &[&["posts"][..], args].concat());
        ["total", "muted_posts", "hidden_posts", "deleted_posts"]
            .map(|field| list[field].as_u64().unwrap())
            .to_vec()
    };
    assert_eq!(counts(&[]), [5, 0, 0, 0]);
    ok(&home, &["mute", "author", &r2.id.to_hex()]);
    ok(&home, &["reading-mode", "trusted"]);
    ok(&home, &["delete", &mine, "--yes"]);
    // Alice answered rms there, so he is not one of those hidden.
    assert_eq!(counts(&[]), [1, 1, 2, 1]);
    assert_eq!(counts(&["--all"]), [2, 0, 2, 1]);
    // The deleted one is Alice's own.
    assert_eq!(counts(&["--others"]), [1, 1, 2, 0]);
    assert_eq!(counts(&["--by", "ggxx"]), [3, 0, 0, 0]);
    let list = ok(&home, &["posts", "--all"]);
    assert_eq!(list["mode"], "trusted");
    let muted: Vec<&Value> = list["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["muted"])
        .collect();
    assert_eq!(muted, [true, false]);

    // And in words, whole when it isn't for a terminal.
    let said = text(&home, &["posts", "--all"]);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[0], "Posts in the groups you follow: 2, 1 new");
    let at = |e: &Event| kremvax_client::view::utc_minute(e.created_at);
    assert_eq!(
        lines[3],
        format!(
            "m  {}  {}  RMS   test.kremvax  Editors · Mine.",
            &r2.id.to_hex()[..8],
            at(&r2)
        )
    );
    assert!(lines[4].starts_with("*  ") && lines[4].ends_with("Editors · Emacs."));
    assert_eq!(
        *lines.last().unwrap(),
        "Not listed: 2 posts from people you don't know, which your reading mode (trusted) \
         hides, and 1 post its author deleted."
    );
}

/// `people` lists who has posted from what is stored here, and asks no relay.
#[tokio::test(flavor = "multi_thread")]
async fn a_front_end_lists_who_has_posted() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let [ggxx, rms] = [(); 2].map(|_| Keys::generate());
    let now = Timestamp::now().as_secs();
    let sign = |builder: EventBuilder, keys: &Keys, days_ago: u64| {
        let at = Timestamp::from(now - days_ago * 24 * 60 * 60);
        builder.custom_created_at(at).finalize(keys).unwrap()
    };
    let group = |name: &str| GroupName::parse(name).unwrap();
    for (keys, name) in [(&ggxx, "ggxx"), (&rms, "rms")] {
        let profile = Metadata::new().name(name).as_json();
        let profile = EventBuilder::new(Kind::Metadata, profile);
        relay.add_event(sign(profile, keys, 9)).await.unwrap();
    }
    let t = thread(&group("test.kremvax"), "Editors", "Which one?");
    let t = sign(t, &ggxx, 8);
    let r1 = reply(&t, &t, "Emacs.", None, None).unwrap();
    let r1 = sign(r1, &rms, 7);
    let lisp = thread(&group("comp.lang.lisp"), "Macros", "Why not?");
    let lisp = sign(lisp, &ggxx, 2);
    for event in [&t, &r1, &lisp] {
        relay.add_event(event.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("people")));
    let nobody = json!({
        "mode": "everyone",
        "people": [],
        "muted_people": 0,
        "hidden_people": 0,
        "deleted_people": 0,
    });
    assert_eq!(ok(&home, &["people"]), nobody);
    ok(&home, &["subscribe", "test.kremvax"]);
    ok(&home, &["sync"]);
    ok(&home, &["browse", "comp", "--scan"]);
    // From here on, everything comes from the local store.
    relay.shutdown();

    // ggxx's post in a group Alice doesn't follow counts too.
    let list = ok(&home, &["people"]);
    let first = &list["people"][0];
    assert_eq!(first["person"]["name"], "ggxx");
    assert_eq!(first["person"]["pubkey"], ggxx.public_key().to_hex());
    let rest = first.as_object().unwrap().iter();
    let rest: serde_json::Map<String, Value> = rest
        .filter(|(field, _)| *field != "person")
        .map(|(field, value)| (field.clone(), value.clone()))
        .collect();
    assert_eq!(
        Value::Object(rest),
        json!({
            "posts": 2,
            "first_post_at": t.created_at.as_secs(),
            "last_post_at": lisp.created_at.as_secs(),
            "groups": ["comp.lang.lisp", "test.kremvax"],
            "muted": false,
        })
    );
    let who = |args: &[&str]| -> Vec<(String, u64)> {
        let list = ok(&home, &[&["people"][..], args].concat());
        let people = list["people"].as_array().unwrap().iter();
        let who = |p: &Value| {
            let name = p["person"]["name"].as_str().unwrap();
            (name.to_string(), p["posts"].as_u64().unwrap())
        };
        people.map(who).collect()
    };
    let [ggxx_2, ggxx_1, rms_1] =
        [("ggxx", 2), ("ggxx", 1), ("rms", 1)].map(|(n, p)| (n.into(), p));
    assert_eq!(who(&[]), [ggxx_2.clone(), rms_1.clone()]);
    assert_eq!(who(&["comp"]), [ggxx_1]);
    assert_eq!(who(&["rec"]), []);
    for args in [&["comp", "rec"][..], &["--count", "3"], &["Not a group"]] {
        let (code, _) = kremvax(&home, &[&["people"][..], args].concat(), "");
        assert_ne!(code, 0, "{args:?}");
    }

    // Who is left out is counted.
    let left_out = |args: &[&str]| -> Vec<u64> {
        let list = ok(&home, &[&["people"][..], args].concat());
        ["muted_people", "hidden_people", "deleted_people"]
            .map(|field| list[field].as_u64().unwrap())
            .to_vec()
    };
    ok(&home, &["mute", "author", &r1.id.to_hex()]);
    assert_eq!(who(&[]), std::slice::from_ref(&ggxx_2));
    assert_eq!(left_out(&[]), [1, 0, 0]);
    assert_eq!(who(&["--all"]), [ggxx_2, rms_1.clone()]);
    assert_eq!(ok(&home, &["people", "--all"])["people"][1]["muted"], true);
    ok(&home, &["reading-mode", "trusted"]);
    assert_eq!(left_out(&[]), [1, 1, 0]);
    assert_eq!(who(&["--all"]), [rms_1]);

    // And in words.
    let day = kremvax_client::view::utc_date(r1.created_at);
    assert_eq!(
        text(&home, &["people", "--all", "test"]),
        format!(
            "People who have posted in test, by first post:\n\
             \n  \
             #  NAME  FIRST       LATEST      POSTS\n\
             m 1  rms   {day}  {day}      1\n\
             \n\
             1 person, 1 post in 1 group. `kremvax posts test --by NAME` lists someone's posts.\n\
             m is someone you muted, or who wrote only in threads you muted.\n\
             Not listed: 1 person you don't know, whose posts your reading mode (trusted) hides.\n\
             This counts the posts on this computer. There may be more you haven't fetched.\n"
        )
    );
}

/// `export` writes what is stored here to a file or a folder, and a relay
/// filled from either gives someone new the same posts.
#[tokio::test(flavor = "multi_thread")]
async fn posts_travel_in_a_file_or_a_folder() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let [ggxx, rms] = [(); 2].map(|_| Keys::generate());
    // In November and December 2026.
    let (november, december) = (1_794_000_000, 1_797_000_000);
    let sign = |builder: EventBuilder, keys: &Keys, at: u64| {
        let builder = builder.custom_created_at(Timestamp::from(at));
        builder.finalize(keys).unwrap()
    };
    for (keys, name) in [(&ggxx, "ggxx"), (&rms, "rms")] {
        let profile = Metadata::new().name(name).as_json();
        let profile = EventBuilder::new(Kind::Metadata, profile);
        relay
            .add_event(sign(profile, keys, november))
            .await
            .unwrap();
    }
    let group = |name: &str| GroupName::parse(name).unwrap();
    let t = thread(&group("test.kremvax"), "Editors", "Which one?");
    let t = sign(t, &ggxx, november);
    let r1 = reply(&t, &t, "Emacs.", None, None).unwrap();
    let r1 = sign(r1, &rms, december);
    let liked = like(&r1, Some(&group("test.kremvax")), None);
    let liked = sign(liked, &ggxx, december + 1);
    let lisp = thread(&group("comp.lang.lisp"), "Macros", "Why not?");
    let lisp = sign(lisp, &rms, december);
    for event in [&t, &r1, &liked, &lisp] {
        relay.add_event(event.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("export")));
    let file = dir.path().join("kremvax.jsonl");
    let folder = dir.path().join("archive");
    let (to_file, to_folder) = (file.to_str().unwrap(), folder.to_str().unwrap());

    // Nothing to export yet, and nothing is made for it.
    let e = err(&home, &["export", "--file", to_file], 1);
    assert_eq!(e["kind"], "nothing_to_export");
    let e = err(&home, &["export", "--folder", to_folder], 1);
    assert_eq!(e["kind"], "nothing_to_export");
    assert!(!file.exists() && !folder.exists());

    ok(&home, &["subscribe", "test.kremvax"]);
    ok(&home, &["sync"]);
    ok(&home, &["browse", "comp", "--scan"]);
    // From here on, everything comes from the local store.
    relay.shutdown();

    let wrote = ok(&home, &["export", "--file", to_file]);
    let bytes = std::fs::metadata(&file).unwrap().len();
    let expected = json!({
        "file": to_file,
        "folder": null,
        "mode": "everyone",
        "posts": 3,
        "people": 2,
        "groups": ["comp.lang.lisp", "test.kremvax"],
        "likes": 1,
        "profiles": 2,
        "trust_lists": 0,
        "deletion_requests": 0,
        "events": 6,
        "bytes": bytes,
        "files": 1,
        "files_written": 1,
        "files_removed": 0,
        "muted_posts": 0,
        "hidden_posts": 0,
        "deleted_posts": 0,
        "unsent_posts": 0,
        "protected_posts": 0,
        "expired_posts": 0,
        "posts_without_thread": 0,
    });
    assert_eq!(wrote, expected);
    let wrote = ok(&home, &["export", "--folder", to_folder]);
    let counts = |v: &Value| {
        ["files", "files_written", "files_removed", "events"].map(|f| v[f].as_u64().unwrap())
    };
    assert_eq!(counts(&wrote), [4, 4, 0, 6]);
    assert_eq!(
        (&wrote["file"], &wrote["folder"]),
        (&Value::Null, &json!(to_folder))
    );
    assert_eq!(wrote["bytes"], bytes);
    let again = ok(&home, &["export", "--folder", to_folder]);
    assert_eq!(counts(&again), [4, 0, 0, 6]);
    assert!(folder.join("test/kremvax/2026-11.jsonl").exists());

    // On standard output come the events alone, the same as in the file.
    let run = |args: &[&str]| {
        let mut kremvax = Command::new(env!("CARGO_BIN_EXE_kremvax"));
        kremvax.arg("--home").arg(&home).args(args);
        kremvax.output().unwrap()
    };
    for args in [&["export"][..], &["export", "--file", "-"]] {
        let out = run(args);
        assert!(out.status.success());
        assert_eq!(out.stdout, std::fs::read(&file).unwrap());
        let said = String::from_utf8(out.stderr).unwrap();
        let first = "Exported 3 posts by 2 people in 2 groups to standard output (";
        assert!(said.starts_with(first), "{said}");
    }
    let said = text(&home, &["export", "--folder", to_folder]);
    let first = format!("Exported 3 posts by 2 people in 2 groups to {to_folder} (");
    assert!(said.starts_with(&first), "{said}");
    assert!(said.contains("\nIt was up to date already: no file changed.\n"));

    // One branch, and who is left out.
    let branch = ok(&home, &["export", "comp", "--file", to_file]);
    assert_eq!(branch["groups"], json!(["comp.lang.lisp"]));
    assert_eq!((&branch["posts"], &branch["likes"]), (&json!(1), &json!(0)));
    ok(&home, &["mute", "author", &r1.id.to_hex()]);
    let wrote = ok(&home, &["export", "--file", to_file]);
    assert_eq!(
        (&wrote["posts"], &wrote["muted_posts"]),
        (&json!(1), &json!(2))
    );
    let wrote = ok(&home, &["export", "--file", to_file, "--all"]);
    assert_eq!(wrote, expected);

    // What makes no sense, or would do harm.
    for args in [
        &["export"][..],
        &["export", "--all"],
        &["export", "--file", "-"],
        &["export", "--file", to_file, "--folder", to_folder],
        &["export", "comp", "--folder", to_folder],
        &["export", "--file", to_folder],
        &["export", "--folder"],
        &["export", "--count", "3", "--file", to_file],
    ] {
        assert_eq!(err(&home, args, 2)["kind"], "usage", "{args:?}");
    }
    let notes = dir.path().join("notes");
    std::fs::create_dir(&notes).unwrap();
    std::fs::write(notes.join("todo.txt"), "Milk").unwrap();
    let e = err(&home, &["export", "--folder", notes.to_str().unwrap()], 1);
    assert_eq!(e["kind"], "not_an_archive");
    assert!(e["message"].as_str().unwrap().contains("todo.txt"));
    let todo = notes.join("todo.txt");
    let e = err(&home, &["export", "--file", todo.to_str().unwrap()], 1);
    assert_eq!(e["kind"], "not_an_archive");
    assert_eq!(std::fs::read_to_string(&todo).unwrap(), "Milk");

    // Someone new has only the archive.
    for (name, path) in [("bob", &file), ("carol", &folder)] {
        let relay = start_relay().await;
        for event in archive::read(path).unwrap().events {
            relay.add_event(event).await.unwrap();
        }
        let url = relay.url().await.to_string();
        let newcomer = dir.path().join(name);
        ok(&newcomer, &["init", "--relay", &url]);
        ok(&newcomer, &["subscribe", "test.kremvax"]);
        ok(&newcomer, &["subscribe", "comp.lang.lisp"]);
        ok(&newcomer, &["sync"]);
        let list = ok(&newcomer, &["posts"]);
        let mut ids: Vec<&Value> = list["posts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| &p["id"])
            .collect();
        ids.sort_by_key(|id| id.as_str());
        let mut expected = [&t, &r1, &lisp].map(|e| json!(e.id.to_hex()));
        expected.sort_by_key(|id| id.as_str().unwrap().to_string());
        assert!(ids.into_iter().eq(&expected), "{list}");
        let shown = ok(&newcomer, &["show", &t.id.to_hex()]);
        assert_eq!(shown["posts"][1]["author"]["name"], "rms");
        assert_eq!(shown["posts"][1]["likes"]["count"], 1);
    }
}

/// Whoever reads the events may stop before the last one.
#[test]
fn an_export_to_a_pipe_may_be_cut_short() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", "ws://127.0.0.1:9"]);
    // More than a pipe holds.
    let store = home.join("data").join("events.db");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let store = Store::open(&store).await.unwrap();
        let group = GroupName::parse("test.kremvax").unwrap();
        for n in 0..8 {
            let body = format!("{n} {}", "Hello. ".repeat(6_000));
            let post = thread(&group, "Long", &body);
            let post = post.finalize(&Keys::generate()).unwrap();
            store.save(&post).await.unwrap();
        }
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_kremvax"))
        .arg("--home")
        .arg(&home)
        .arg("export")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    assert_eq!(&first, b"{");
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
}

/// What `relay` has with the id `id`.
async fn relay_event(relay: &MockRelay, id: &str) -> Event {
    let client = Client::default();
    client.add_relay(relay.url().await).await.unwrap();
    client.connect().await;
    let filter = Filter::new().id(EventId::from_hex(id).unwrap());
    let found = client.fetch_events(filter).await.unwrap();
    client.shutdown().await;
    found.into_iter().next().unwrap()
}

/// `raw` prints the event a post is, as its author signed it.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_is_shown_as_the_event_it_is() {
    let relay = start_relay().await;
    let url = relay.url().await.to_string();
    let ggxx = Keys::generate();
    let group = GroupName::parse("test.kremvax").unwrap();
    let sign = |builder: EventBuilder| builder.finalize(&ggxx).unwrap();
    // The second has a character that reorders the text after it.
    let t = sign(thread(&group, "Editors", "Which \"one\"?\n\nSay."));
    let odd = sign(reply(&t, &t, "\u{202e}scamE", None, None).unwrap());
    let gone = sign(reply(&t, &t, "Never mind.", None, None).unwrap());
    let request = sign(EventBuilder::new(Kind::EventDeletion, "").tag(Tag::event(gone.id)));
    let note = sign(EventBuilder::new(Kind::TextNote, "Elsewhere"));
    for event in [&t, &odd, &gone] {
        relay.add_event(event.clone()).await.unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    ok(&home, &["init", "--relay", &url]);
    let features = ok(&home, &["version"])["features"].clone();
    assert!(features.as_array().unwrap().contains(&json!("raw")));
    ok(&home, &["subscribe", "test.kremvax"]);
    ok(&home, &["sync"]);
    // From here on, everything comes from the local store.
    relay.shutdown();

    let hex = t.id.to_hex();
    assert_eq!(text(&home, &["raw", &hex[..8]]), t.as_json() + "\n");
    // With --json it is the same, since it is one JSON object already.
    let v = ok(&home, &["raw", &t.id.to_bech32().unwrap()]);
    assert_eq!(v, serde_json::to_value(&t).unwrap());
    let said = text(&home, &["raw", &odd.id.to_hex()]);
    assert!(said.contains(r#""content":"\u202escamE""#), "{said}");
    assert_eq!(Event::from_json(&said).unwrap(), odd);
    // Nothing was marked read.
    assert_eq!(ok(&home, &["groups"])["groups"][0]["unread"], 3);

    // What there is no event for, or none of a post.
    let store = Store::open(&home.join("data").join("events.db"))
        .await
        .unwrap();
    for event in [&request, &note] {
        store.save(event).await.unwrap();
    }
    for (id, kind) in [
        (gone.id, "deleted"),
        (note.id, "not_a_post"),
        (EventId::from_byte_array([7; 32]), "not_found"),
    ] {
        let e = err(&home, &["raw", &id.to_hex()], 1);
        assert_eq!(e["kind"], kind, "{e}");
        assert_eq!(e["id"], id.to_hex()[..8]);
    }
    assert_eq!(err(&home, &["raw"], 2)["kind"], "usage");
    assert_eq!(err(&home, &["raw", &hex, "--all"], 2)["kind"], "usage");
}
