# ADR 0011: Homer in the browser the person already uses

Status: accepted

## Context

Homer has a Chrome window of his own (ADR 0008), with its own profile. That
keeps the person's accounts private, but most of what people want from an
assistant is behind a sign-in: mail, orders, bookings, the page they are
looking at. Since Chrome 136 the everyday profile cannot be controlled over
the DevTools protocol, and Firefox never allowed it. Clicking on pictures of
the screen is slow and inexact.

A browser of our own was considered and turned down: it would need every
security fix within days, has no licence for protected video, and nobody's
passwords and bookmarks are in it.

## Decision

A small extension, "Homer for Iliada" (`crates/iliada-control/extension`), the
same for Chrome, Chromium and Firefox.

- The browser starts `iliada-browser-bridge` for it (native messaging). It
  passes messages between the extension and a socket, and decides nothing.
- `iliada-run` makes one folder for each browser, and `iliada-control` listens
  in it. The browser sees the folder read-only, so the socket itself says
  which browser speaks.
- The browser only answers. It cannot ask Homer or the computer for anything.
- Every request passes the same gate as the rest of app control: the person's
  answer for this browser (`browser:<app>`, apart from the answer for Homer's
  own window), the Stop key, the banner and the log. Full access does not
  skip that question.
- Nothing is read before the yes, not even the name of a button.
- Reading is at once. What sends, submits, deletes, buys or posts is asked,
  and so is a button that does not say what it does. All a button says about
  itself counts, its shown text and its hidden label.
- Private windows are closed to the extension, passwords and card numbers are
  neither read nor typed, and what pages say goes to the model as untrusted.

## How it gets into the browser

Chrome on Linux installs a signed extension that comes with the computer, and
does not ask. So Iliada only puts it there after the person said yes to
Homer, and takes it away when they change their mind. The signed file is in
the repository (`homer.crx`, made by `scripts/pack-extension.mjs`); a test
checks that it is the one in the sources.

Firefox only takes extensions signed by Mozilla. The code is ready for it; the
signing is still to do.

## Limits

- An app that runs with extra isolation (its own small computer) has no line
  to Homer.
- Pages of the browser itself and of its extension store are closed to
  extensions.
- Presses come from the extension, not from a mouse. A few sites ignore those;
  Homer's own window, or the screen, still work there.
- Only Enter and Escape can be pressed as keys.
