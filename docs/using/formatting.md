# Formatting in posts

A post is plain text with a small part of Markdown. This page lists what
the graphical client formats today, and what it shows as typed.

![A post in the graphical client with a quote, italic and bold words, code
in a sentence, a code block and a link](../images/formatting.png)

That post was typed like this:

````
> How do I square a number in Lisp?

Write a function. This one is *short*, but it's a **real** function, and you call it like any other: `(square 7)`

```lisp
(defun square (x)
  (* x x))
```

There's plenty more to read at https://interlisp.org/
````

## What works

| You type | You get |
|---|---|
| `*emphasis*` | *emphasis* |
| `**strong**` | **strong** |
| `***both***` | ***both*** |
| `` `code` `` | `code` |
| `>` at the start of a line | a quote; `>>` is a quote inside a quote |
| `- item` or `* item` | an item of a list |
| `1. item` | an item of a numbered list |
| ```` ``` ```` on the lines before and after | a code block |
| `https://interlisp.org/` | a link |
| `@name` | a mention of someone you trust, who is told about it |
| a link from **Copy link** in a post's **⋯** menu | a link to that post, with its subject, author and date |

- **Lines** break where you break them, and a blank line starts a new
  paragraph.
- **Emphasis** has to end on the line it starts on.
- **Lists** can go inside each other: indent the inner one by two spaces or
  more. Indent the second line of an item too, or it ends the list.
  They are new: 0.1.0-alpha.24 and older show them as typed.
- **Numbers** stay as you type them, and a list can start at any number. If
  you type `1.` for every item, Kremvax counts for you. In a list inside
  another they show as letters (A, B, C), so "see step 2" won't match.
- **Code blocks** can name their language after the first backticks, as in
  ```` ```lisp ````. The name shows in the corner; the code isn't colored.
- **Links** need their `http://` or `https://`.
- **A backslash** is only a backslash. To show asterisks around a word, put
  it in backticks.

## What shows as typed

| Markdown | For now |
|---|---|
| Task lists: `- [ ] task` | An item of a list, with the brackets as typed |
| Lists with `+` | Use `-` or `*` |
| Headings: `# Title` | |
| Links with their own text: `[text](https://…)` | The address in it is a link |
| Images: `![text](https://…)` | The address in it is a link. Kremvax doesn't load images, because that tells their host who is reading |
| Tables | In a code block, the columns line up |
| `~~strikethrough~~`, `_underscores_` for emphasis, `---` for a line across | |
| Code blocks by `~~~` or by indentation | Use three backticks |
| Footnotes, math | |

HTML shows as typed too, and that one won't change: a post can't run or
load anything.

## Other programs

A post travels as text, and each program decides how to show it. The
command-line tool prints it as typed, with mentions by name. The Emacs
client gives quotes, code and links a look of their own.

## Missing something?

This list isn't final. If there's something you'd use, say so in
`nostr.apps.kremvax`, or open an issue:
https://github.com/dharmatech/kremvax/issues

## Read more

- [Getting started](README.md)
- [The graphical client](graphical-client.md): a tour of the screens
- [The protocol](../spec.md#44-body-text), section 4.4: the exact rules
- [All documentation](../README.md)
