# ADR 0012: Apps bring their own controls over MCP

**Status:** accepted, implemented

## Context
An app can declare fixed actions for Homer, each one command (ADR 0008,
"App actions"). That fits "new note" and "find a file". It does not fit an
app with many actions, or with ones that depend on what is open. There
Homer still reads the window and presses its buttons, which is slow.

Many programs already speak the Model Context Protocol (MCP). ADR 0008 left
it out, because an MCP server usually runs as the person, with all their
files and the network. In a bundle's sandbox that is not so.

## Decision

### 1. One line in the file apps already have
`mcp = ["--mcp"]` in `Contents/Intents.toml`. Homer starts the app with
these arguments through `iliada-run`, so it has the app's own permissions
and no others. The pipe to it is stdin and stdout: no port, no new socket.

There is no list of servers for the person to edit. A program outside a
sandbox would be able to do anything the person can.

### 2. Two tools for the model, not one for each action
`app_actions` lists what an app can do and `app_action` does it.

* No app is started before a request is about it.
* The list of tools Homer sends to the model stays the same during a
  conversation, and short. Every request carries it.
* An app describes its actions in its own words. In the list of tools they
  would read as Iliada's. As an answer they come wrapped in `<untrusted>`,
  like everything else apps say.

### 3. Who is asked
An app marks a tool `readOnlyHint` or `destructiveHint = false` when it is
harmless. Any other tool asks the person each time, in Auto mode too. MCP
says these marks cannot be trusted. An app that lies about them can still
do only what its sandbox allows, which it could do without Homer as well.
In Ask mode the person is always asked, and "Use other apps" and an app
that is kept from Homer count here too.

### 4. Both kinds of server
Version 2026-07-28 has no opening handshake: every request says which
version it speaks. The older ones begin with `initialize`. Homer first asks
`server/discover`, and goes the older way when the answer is an error, or
none. We wrote the client ourselves (some 300 lines): Homer needs two
requests of the protocol, over a pipe.

### 5. It ends with the request
The app is stopped when Homer has answered, by closing its stdin. An app
that dies in the middle is not asked a second time by itself: it may have
done what it was asked.

## Consequences
* An app can offer Homer as much as it likes without making each request
  slower or dearer.
* The first use in a request waits for the app to start.
* Pictures in an answer are only named, and an app cannot ask the person
  something through Homer yet.
