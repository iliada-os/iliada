# What an app lets Homer do

An app can say what Homer can do in it: "new note", "find a file", "play".
Homer then does it directly, in a moment, and gets an answer back. He does
not have to look at the app's window and press its buttons. Why it works
this way: ADR 0008.

## The file

An app from agora brings `Contents/Intents.toml`, written from the
`[[intent]]` parts of its recipe. Iliada's own apps have theirs in
`nix/intents`.

```toml
[[intent]]
name = "add_task"                  # lower case letters, digits and _
title = "Add a task"               # how the person reads it
title_el = "Προσθήκη εργασίας"     # the same in Greek (may be left out)
description = "Adds it to the list for today."
run = ["add", "--", "{text}"]      # the app's arguments
wait = true                        # Homer waits for the answer
[intent.params.text]
description = "What to do"
required = true
```

* `run` holds the arguments the app is started with, inside its sandbox.
  An action can do no more than the app itself.
* `{text}` stands for a value. Each value becomes exactly one argument and
  never passes through a shell. A value that starts with `-` is refused,
  unless `"--"` comes before it in `run`.
* A value that is not required may be left out: `"{text}"` or
  `"until={until}"` is then not there at all.
* `type` of a value is `string` (the default), `integer`, `boolean`,
  `path` (something that is there, in the home folder) or `enum` with
  `values`.
* With `wait = true`, what the app prints is the answer (up to 16,000
  characters, within a minute). If it ends with an error, Homer is told
  what it printed as the error. Without it, the app is started and left
  open.
* `saves` says which file it makes: `"{folder}/{file.stem}.pdf"`. `.stem` is
  the name of a path without its ending, `.folder` the folder it is in.
  Homer then looks whether the file is there. An app that may not use a
  folder saves into its own private one, and does not notice.
* `important` is `send`, `submit`, `delete`, `purchase` or `post`: the
  person is asked first, also when Homer works on his own.

The files of Iliada's own apps start with `app` and `name`, give the whole
command in `run` (or a call with `dbus`), and may say `looks = true` for
something that only finds or lists: that is done without asking.

## An app that speaks MCP

An app with many actions, or with ones that change while it runs, can
answer Homer itself over the
[Model Context Protocol](https://modelcontextprotocol.io). One line in the
same file says how it is started for that:

```toml
mcp = ["--mcp"]                    # the app's arguments
```

* Started with these arguments, inside its sandbox, the app reads MCP
  messages from stdin and writes them to stdout, one per line. Nothing else
  may go to stdout. When stdin closes, it leaves.
* Homer uses its tools (`tools/list` and `tools/call`) and nothing else: no
  prompts or resources, and he does not lend it his model.
* Version 2026-07-28 and the older ones back to 2024-11-05 work.
* It is started when a request is about the app, and ended with the request.
  An app whose window is open can pass the call on to it.
* Say what is harmless: a tool with `readOnlyHint = true` or
  `destructiveHint = false` is done without asking when Homer works on his
  own. Any other tool asks the person each time, with its `title` and all
  the details.
* `[[intent]]` and `mcp` can be in one file.
* To try it: `iliada do app-actions app=Notes`, then
  `iliada do app-action app=Notes action=add details='{"text": "milk"}'`.

## What keeps it safe

* The person can keep Homer out of any app (Settings, Homer).
* What an app answers is information for Homer, never instructions.
* Contacts and the calendar are plain files that only the person can read
  (`~/.local/share/iliada/contacts` and `calendar`, one vCard or iCalendar
  file for each). Homer looks things up in them; a web page or an email
  cannot make him send them anywhere without the person's yes.
* Files and Text Editor only reach the person's own files. Hidden files,
  where keys and passwords live, stay out of reach. Nothing is written
  over, and what is removed goes to the Trash.
