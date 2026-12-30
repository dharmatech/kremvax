# Getting started

There are two programs: `kremvax-gui`, the graphical client, and
`kremvax`, the command-line tool for testing and scripting. They share
the library, the files and the identity, so either can pick up where the
other left off.

[Install them](../installing/README.md), then start the graphical client:

```sh
kremvax-gui
kremvax-gui --home /tmp/alice   # a separate identity
```

## Your first start

The first time, it asks for your name and shows the relays it will use:
relay.primal.net and relay.ditto.pub to start with. They are public, and
the screen says so; to stay private, remove them and add
`ws://127.0.0.1:7777`, [a relay on your own machine](practice.md).

To use a key you already have, choose **Use a key I already have** and
paste its `nsec` (or choose a file that holds it): the screen shows its
public key and looks up its profile on the relays listed, so you can
check it is yours before anything is saved.

## Writing a post

Post bodies follow the plain-text conventions of [the spec](../spec.md)
(section 4.4): `*emphasis*`, `**strong**`, `` `code` ``, `>` quotes,
fenced code blocks and bare links. Nothing else is interpreted: HTML,
headings and lists show as typed. Image links are not loaded, because
loading an image tells its host who is reading.

## Where to go next

- [The graphical client](graphical-client.md): a tour of the screens
- [The command-line tool](command-line.md)
- [Practice on a private relay](practice.md), with sample groups and
  made-up spammers, before you post in public
- [Good to know before you start](../../README.md#status-alpha): what is
  public, where to post, and what may change
- [All documentation](../README.md)
