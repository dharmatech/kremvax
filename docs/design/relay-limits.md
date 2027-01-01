# What relays accept in one question

Date: 2026-12-31. Read from the source code of relay software and of other
clients, at the versions named. No relay was asked anything, so what a
public relay really sets may differ.
[Two commands](relay-ranking.md#what-only-a-real-relay-can-tell) would tell
for the default relays.

It belongs to [the ranking](relay-ranking.md) of ideas for asking relays for
less.

## Relay software, as it comes

A question (`REQ`) has one or more parts (filters). A part has lists: of
ids, authors, kinds, or the values of one tag.

| Software | Parts in a question | Values in a list | One message | Items back | Questions open at once | How often |
|---|---|---|---|---|---|---|
| [strfry](https://github.com/hoytech/strfry) 1.1.4 | 200 | About 2,000 ids. Names: 65 KB together, 255 bytes each | 131 KB, then it hangs up | 500 | 200 | No limit |
| [ditto-relay](https://github.com/soapbox-pub/ditto-relay) 2.5.2 | 100 | 20,000 | 4 MB | 1,000, and 100 if the question names no number | 20 | No limit |
| [khatru](https://github.com/fiatjaf/khatru) | No limit | No limit | 512 KB | The operator's choice | No limit | If the operator wants: 100 parts at once, then 20 a minute |
| [nostream](https://github.com/Cameri/nostream) 3.19 | 10 | 2,500 in a part, all lists together | 524 KB | 5,000 | 10 | 240 messages a minute |
| [nostr-rs-relay](https://github.com/scsibug/nostr-rs-relay) 0.10 | No limit | No limit | 131 KB | No limit | 32 | Off |
| rnostr 0.5.2 | 10 | Not looked at | 524 KB | 300 | 20 | Not looked at |

- `relay.primal.net` ran strfry 1.1.3 in December, and `relay.ditto.pub`
  called itself ditto-relay 2.5.2.
- strfry also takes at most 3 tags in a part. khatru's strict setting refuses
  a part with more than 2 tags and more than 4 tags and kinds together.
  Kremvax's parts have one tag, and that for likes of your posts has two.
- Too much is answered in different ways: strfry and khatru refuse the
  whole question, nostream sends a notice, and strfry hangs up on a message
  that is too long.
- Negentropy (NIP-77) is on in strfry and ditto-relay as they come, and off
  in khatru and nostream. Counting (NIP-45) is on in strfry, ditto-relay and
  nostream.

## What it means for Kremvax

- **One question can name all groups.** 1,000 group names are 26 KB, well
  inside every limit. About 2,000 is the most.
- **Several parts save nothing on khatru,** which counts each part against
  its limit. Many names in one part count once. Ten parts is the most that
  works everywhere.
- **Seven open questions fit everywhere.** Today's sync, left open, would be
  34: too many for ditto-relay (20) and nostream (10).
- **A question could name 500 posts** where it names 200 today, and no
  more: many relays send at most 500 items back.
- **Always name a number.** Kremvax asks for 500. Without one, ditto-relay
  sends 100 and nostr-rs-relay everything.
- **Relays have begun to limit downloads.** ditto-relay 2.5.3 allows each
  address 64 MB at once, then 262 KB a second. Amethyst's source quotes a
  relay that allows 1 MB a minute. A quiet sync is far inside both. A first
  scan in Browse is not inside the second: one person's took 3.7 MB from
  `relay.ditto.pub`, and with 10,000 posts on a relay it is 10 MB.

## What other clients do

| Client | From when it asks again | Likes and deletions | People |
|---|---|---|---|
| [Amethyst](https://github.com/vitorpamplona/amethyst) | Its own clock when the last answer ended, for each relay. Not moved when an answer was cut short | Only for posts on screen, by id, in 2 parts for each relay. Likes of your posts by `#p` | Only those on screen, 100 to a part |
| Flotilla, which polls every 2 minutes | The time it last asked, less 1 minute | A group's deletions by kind, on a relay for that group alone | |
| Coracle, welshman | The clock when the relay was last heard from. Or the newest stored post, less 1 hour | Your own deletions by author. Negentropy where offered | By age: 1 hour in welshman |
| [Gossip](https://github.com/mikedilger/gossip) | Now, at each start. Older posts page by page | Only for posts on screen. A comment warns that relays dislike it done often | By age: 20 minutes |
| notedeck | Now, when an answer ended in full | Not looked at | |
| nostr-sdk, for relay lists | After 24 hours: negentropy, or "newer than the one I have" | | |

- **Asking from the time of the last question is the usual way.** Margins
  are 0, 60 seconds or 1 hour. Most clients accept losing a post that
  arrives late, and Amethyst's library says so.
- **Nobody asks for likes by kind,** and nobody counts to see whether
  something is new.
- **Most keep to 10 parts in a question,** and hang up 10 to 30 seconds
  after the last answer. chorus counts a clean hang-up in a client's favor.
- **Nobody else has groups to ask by.** They load likes for what is on
  screen. Kremvax reads offline, so it wants them stored. The group's name
  is what lets it ask cheaply.

## Drafts worth watching

- **A number for each event, in the order it arrived,** with the relay
  saying the last number even when nothing matched: the changes feed draft,
  [pull request 2196](https://github.com/nostr-protocol/nips/pull/2196).
  It is what [our own relay](relay-traffic.md#further-out-our-own-conventions-and-our-own-relay)
  would offer, as a shared convention. It also ends the trouble with posts
  that arrive late.
- **The relay saying whether an answer was cut short** (NIP-67): merged as
  a draft. Kremvax guesses today, from 20 items on.
