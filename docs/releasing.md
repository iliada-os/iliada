# Releasing Iliada

A release takes one button and one merge.

## The one-button way

1. Write the release notes under `## Unreleased` in `CHANGELOG.md` (they
   are usually there already: each change adds its own line).
2. On GitHub: **Actions**, **Release prepare**, **Run workflow**. Enter the
   new version (`MAJOR.MINOR.PATCH`, higher than the one in `VERSION`, for
   example `0.2.8`) and run it.
3. A pull request **Release 0.2.8** opens. It sets the version everywhere
   (`VERSION`, both Cargo workspaces, the three lock files) and moves the
   Unreleased notes under `## 0.2.8 (date)`. Its description is those notes.
4. Run the checks on it: **Actions**, **Check**, **Run workflow**, branch
   `release-0.2.8`. (GitHub does not start workflows for a pull request
   that GitHub Actions opened, so Check does not run on its own.)
5. Merge it. **Release publish** then tags `v0.2.8`, creates the GitHub
   release with those notes (a draft at first) and starts **Release**, which
   fills `cache.iliada-os.com`, signs the update, uploads it and the source,
   builds the installer ISO, and publishes the release. Installed systems
   see the update from then on (Settings, Updates).

6. Add the release to `nix/tests/releases.nix`, so every later change is
   tested as an update from it. Its commit is `git rev-parse v0.2.8^{commit}`
   and its hash is
   `nix flake metadata --json github:iliada-os/iliada/v0.2.8 | jq -r .locked.narHash`.

Nothing is pushed to `main` by the workflows; the version change arrives
through the pull request. Running Release publish again for a version that
is already tagged does nothing.

### One-time setup

GitHub Actions must be allowed to open pull requests: **Settings**,
**Actions**, **General**, **Workflow permissions**, tick **Allow GitHub
Actions to create and approve pull requests**. Without it, Release prepare
pushes the branch and stops with a link to open the pull request by hand.

## By hand

The same steps without the Actions tab:

```sh
scripts/bump-version.sh 0.2.8      # version everywhere, dated changelog
git switch -c release-0.2.8
git commit -am "Release 0.2.8"
git push origin release-0.2.8      # then open and merge the pull request
```

Merging still runs Release publish. Pushing a tag yourself
(`git tag -a v0.2.8 -m "Iliada 0.2.8" && git push origin v0.2.8`) starts
Release directly, as before; Release publish then sees the tag and does
nothing.

## What Release does

`.github/workflows/release.yml`, only on `iliada-os/iliada`, with the
organization secrets `ILIADA_CATALOG_KEY`, `ILIADA_CACHE_KEY`,
`R2_ACCOUNT_ID`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY`:

* Builds an installed system from the tagged source and uploads to
  `cache.iliada-os.com` whatever `cache.nixos.org` does not already have
  (signed with the cache key), so computers download instead of compiling.
* Packs `iliada-<version>-source.tar.zst`, signs `release.json`, and uploads
  them to the GitHub release that Settings, Updates fetches.
* Builds the installer ISO and puts it and a `.sha256` in the same R2 bucket
  under `iso/`. The free tier is 10 GB; old files are never deleted.

## Afterwards: the website

When the ISO is there, change the download button on iliada-os.com
(`index.html` in `iliada-os/website`): the version, the size and the checksum
from `iso/iliada-<version>-x86_64-linux.iso.sha256`. Take new pictures
(`img/shots/`) when the desktop looks different. Merging there publishes it.

## When a run fails

A failed run can be started again from the Actions tab (**Release**, **Run
workflow**, the tag). `scripts/publish-release.sh` and
`scripts/push-cache.sh` remain a local fallback; do not run them at the same
time as the workflow.
