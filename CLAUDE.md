# Working on Iliada

Iliada is a Mac-like OS for ordinary people on NixOS and COSMIC, with apps
as sandboxed `.app` bundles. The aim is the best, simplest and coolest
experience: calm defaults, plain words, nothing a normal person has to learn.

## The TODO list

- Read `TODO.md` before starting any work, and again before moving on to
  the next thing.
- Take the first item under "Next" unless the person asks for something
  else. Say which item you are working on.
- When an item is done, delete it from `TODO.md` in the same pull request
  that does it. Do not leave finished items behind.
- Work you find along the way that does not belong in the current change
  goes into `TODO.md` (under "Next" in its place, or "To check").

## Where things are

- `crates/`: the core (system service, CLI, store, sandbox, Homer...). One
  workspace with the root `Cargo.toml` and `Cargo.lock`.
- `apps/`: the COSMIC desktop apps (Settings pages, agora, installer,
  Search, Notification Center). A separate workspace with its own
  `apps/Cargo.lock`.
- `nix/`: NixOS modules (`nix/modules`), machines (`nix/hosts`), patches to
  COSMIC (`nix/patches`), branding and wallpapers (`nix/branding`).
- `docs/`: install, using, releasing (`docs/releasing.md`), architecture.

## Tests

- Every bug fix comes with a test that fails without the fix. Run it on the
  old code once to see it fail.
- New behaviour gets unit tests wherever it can: put the deciding part in a
  plain function and test that (`#[cfg(test)]` next to the code).
- What a unit test cannot reach (services, updates, the sandbox, the
  desktop) gets a system test in `nix/tests`. If something can only be
  checked by hand, say so in the pull request.
- Test the whole kind of bug, not only the one case that was found.
- Anyone on an earlier release must always be able to update.
  `system-update` boots real older releases (`nix/tests/releases.nix`) and
  updates them to the current code. Add each new release to that list.
- A one-off service (`Type = "oneshot"`) needs `restartIfChanged = false` or
  a `TimeoutStartSec`, or an update can wait for it for ever
  (`nix/tests/one-off-jobs.nix` checks).

## Checks before a pull request

- Core: `nix develop --command cargo fmt --all -- --check`, then
  `cargo clippy --workspace --all-targets --features iliada-catalog/builder -- -D warnings`
  and `cargo test --workspace --features iliada-catalog/builder` (this is what
  CI runs).
- Apps: the same in `nix develop .#apps`, from `apps/` (CI's `apps` job).
- Anything people see (desktop, Settings, installer, boot menu): try it in
  the dev VM (`nixosConfigurations.dev-vm-x86_64.config.system.build.vm`)
  and look at screenshots. Many bugs this project had only showed there.
- Every change people notice gets a line under `## Unreleased` in
  `CHANGELOG.md`.

## Things that are easy to get wrong

- A core crate's dependencies are in three lock files: `Cargo.lock`,
  `apps/Cargo.lock` and `nix/patches/cosmic-settings-iliada.Cargo.lock`
  (COSMIC Settings builds `iliada-settings` in). Avoid new dependencies in
  `iliada-settings` when you can.
- Regenerate a COSMIC patch with git against pristine source (apply the old
  patch, commit, edit, `git diff`), never by editing the hunks by hand.
- Writing COSMIC settings files directly: write into a `.atomicwrite...`
  subfolder and move the file into place, as cosmic-config does. Its
  watchers ignore a rename within the same folder, so the running desktop
  would miss the change.
- nixpkgs' `cosmic-panel` ships no default panel settings; Iliada installs
  them (`nix/modules/desktop.nix`). Panel changes need the full schema.
- Nix only sees files tracked by git: `git add` new files before building.
- Version numbers: never by hand; `scripts/bump-version.sh` or the Release
  prepare workflow (`docs/releasing.md`).

## Writing

- Plain, friendly words in the interface, docs and commit messages; say
  what people can do, not how it works inside.
- No em dashes and no double dashes as punctuation in docs, workflow text
  or commit messages.
- The interface is in English and Greek: add both translations.
- Do not put personal machine names, addresses, logins, or a test
  computer's hardware inventory in the repo, in TODO.md, or in commit
  messages.
