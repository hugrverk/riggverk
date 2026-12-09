# Release

Run the repository release check from the repository root:

```bash
./scripts/release-check.sh
```

It writes only ignored build artifacts in the repository and temporary directories. Apply smokes run against a temporary `HOME`, workspace, and backup root, so the real home is never touched. Each step names the script that owns its checks; [MAINTAINING.md](./MAINTAINING.md) ("Where guards live") says what each one protects and how to run it alone. In outline it runs:

- `git status --short` and `git diff --check`, the toolchain, and `bash -n` on every tracked shell script
- generated files are current (`python3 scripts/generate.py check`): agent adapters, rule adapters, OpenCode config snapshot, bundled what's new, pre-manifest ownership, rules history, shipped digests
- every `scripts/test_*.py`, including the Codex merge secret-marker test, and the app version check
- README and docs drift, skill catalog and routing, the frozen workspace copy list and the curated Library docs registry
- bundle content (`check-bundle-content.py`), the Cursor profile, the bundled merge-script tests, the OpenCode permission contract, harness ids, the managed-installation contract and Rust shell spawns
- source scans (`check-source.py`): product identity, Tauri config, startup order, forbidden patterns (shell command strings, `eval`, remote skill installs) and UI rules
- frontend: `npm run typecheck`, `npm test` and `npm run build`
- Rust: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`
- the pre-manifest upgrade smoke and the Tauri runtime smoke (`smoke-tauri-runtime.sh`)

It does not drive the Tauri webview, install into a real profile, or read `.env` files.

This local check is the gate: run it before merging and before a release. GitHub Actions runs on pull requests and pushes to main: the repository checks and the Rust tests in four cargo-nextest partitions on Linux, the Windows checks (`windows-checks.yml`), and on pushes to main the whole gate on macOS. CI builds the Linux packages of a release when the Linux release build workflow is started by hand (step 3); it signs nothing and holds no secret. The Bash release check is macOS and Linux only (WSL behaves as Linux); use the app on Windows.

## Cutting a release

Releases are cut from a maintainer's Mac; GitHub Actions only builds the Linux packages. A release is, on GitHub Releases, a disk image and a zip of the same macOS app, an AppImage, a deb and an rpm of the same Linux build, and a `SHA256SUMS` file. The macOS app is built, ad hoc signed and uploaded from a maintainer's Mac; the Linux packages are built by the workflow `.github/workflows/linux-release-build.yml` (or on a Linux machine with `release.sh build-linux`), which hands them to the Mac as a draft build candidate on GitHub, and `publish` uploads everything. The macOS app is universal: one bundle runs on Apple silicon and Intel Macs. The Linux packages are x86_64 and need glibc 2.35 or newer (Ubuntu 22.04, Fedora 36 and later).

Versions are CalVer `YYYY.M.N`, which is valid semver: the year, the month without a leading zero, and a counter inside that month that starts at 1 (`2026.10.1`, `2026.10.2`, `2026.11.1`). Tags are `v<version>`. Other tags (`app-v0.1.0`, `v0.1.0-rc.1`) are ignored. The next version is computed from the tags and today's date, so the counter restarts when the month changes.

Needs: a Mac (`codesign`, `ditto`, `hdiutil`, `lipo`), `python3` 3.11 or newer first on `PATH` (`scripts/release.sh` stops with a message otherwise), `gh` logged in, Rust through `rustup` with both Mac targets, and `npm ci` done:

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin   # once; publish stops when one is missing
```

The workflow needs nothing set up. A Linux machine that builds instead needs rootless `podman`, `python3` 3.11 or newer, `git`, `ssh-keygen` (OpenSSH 8.2 or newer) and `gh` logged in, and an SSH key whose public key is in `scripts/linux-build-signers` (see step 3); the build itself runs in a pinned Ubuntu 22.04 image (`scripts/linux-build.Containerfile`), so the host's own Node, Rust and libraries do not matter.

The disk image's window layout is set through Finder, so the first `publish` (or any `tauri build` of the disk image) asks once to let the terminal control Finder; allow it, or turn it on in System Settings, Privacy & Security, Automation.

### 1. Prepare

From a clean `main` that equals `origin/main`:

```bash
./scripts/release.sh prepare --dry-run   # prints the version, the notes draft and every step; changes nothing
./scripts/release.sh prepare
```

`prepare` computes the next version and drafts `release-notes/<version>.md`. It bumps the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, refreshes both lock files (`cargo check`, `npm install --package-lock-only`; it stops if they change anything but the app version), regenerates `src/generated/release-notes.json`, runs the full `scripts/release-check.sh`, commits `chore(release): <version>` on `release/v<version>`, pushes it and opens a pull request. If anything fails before the commit it undoes its local changes and returns to `main`. A dry run still runs `git fetch` and read-only `gh` and `git ls-remote` lookups.

The first release has no CalVer tag to start from, so the draft lists every merged pull request. Use `--since REV` (for example `--since app-v0.1.0`) to start later, and trim by hand.

### 2. Edit the notes

The draft is the pull request titles that were merged into `main` since the previous release tag. Merge commits (`Merge pull request #N ...`) and squash commits that end in `(#N)` are read; direct pushes and rebase merges are not, so add those by hand.

- `feat` goes under **New**, `fix` under **Fixes**, every other type and every title without a type under **Other**. The `type(scope):` prefix is removed, the first letter is capitalized, and `(#N)` is kept for the GitHub page. The release pull request itself is skipped.
- **Other** starts with a comment saying so: delete the section to keep chores, refactors and docs out of the notes.
- **Install** is the Gatekeeper hint for the GitHub release page only. The app leaves it out. Keep it in every release.
- Edit freely, then regenerate the data the app bundles and push:

  ```bash
  python3 scripts/generate.py write --only release-notes
  git add release-notes src/generated/release-notes.json && git commit -m "docs(release): edit the notes" && git push
  ```

  `release-check.sh` fails with `python3 scripts/generate.py write` in the message when the bundled file is stale.

The same file is the GitHub release body and the app's "what's new". The app shows the notes since the version a user last saw once, on the first launch after an update (the overlay of `?`: Escape closes it, `j`/`k` scroll), and `:whatsnew` opens all of them at any time. A fresh install records its version and shows nothing. An install that predates `last_seen_version` also counts as fresh once, so the first update that carries the field shows nothing; every one after it does.

### 3. Build the Linux packages

Merge the pull request, then start the Linux release build on `main` (nothing else merged in between), from the Actions tab or with:

```bash
gh workflow run linux-release-build.yml --ref main
```

Start it only after the merge: the build stops when the version on `main` already has a release tag, which is the case until the release pull request is in.

The workflow has two jobs. The first may only read the repository: it runs `./scripts/release.sh build-linux --ci`, the container build described below, and leaves the three packages under their release names with `linux-build.json`, which records the version, the commit and the SHA-256 of each package. The second checks out and runs nothing from the repository: it checks that stamp against the commit of the run, makes a GitHub artifact attestation for each package, and uploads the four files as the **build candidate** `linux-candidate-v<version>` (see below). An attestation is signed with a short-lived certificate that GitHub issues to the run; the certificate names the workflow file and the commit, neither of which a workflow can set itself, and the signature is recorded in a public transparency log. The workflow uses no cache and no secret, and it never runs for pull requests.

#### On a Linux machine instead

The workflow replaces this; it stays as the way to build when GitHub Actions is not available. On the Linux machine, on `main` (pulled, nothing else merged in between):

```bash
./scripts/release.sh build-linux --dry-run
./scripts/release.sh build-linux
```

`build-linux` makes the same checks as `publish` below (version files, notes, no tag or release yet, `main` ends with the release pull request; `--allow-newer` as there), then runs `scripts/linux-build.sh --no-cache-volumes`: `git archive HEAD` is built in the Ubuntu 22.04 image (glibc 2.35) with no cache volume that an earlier build could have written (crates and npm packages are fetched anew each time; the AppImage tools of the Tauri bundler and the AppImage runtime are in the image, pinned by SHA-256 in `scripts/linux-build.Containerfile`, and the build fails if the bundler downloads one after all or if the locked `@tauri-apps/cli` is not the version those pins were made for), which fails unless the binary needs glibc 2.35 or older, the AppImage holds the one `riggverk` binary and its `default-workspace` equals `resources/default-workspace`. It writes the packages under their release names to `release/linux/` (`Riggverk-v<version>-linux-x86_64.AppImage`, `Riggverk-v<version>-linux-amd64.deb`, `Riggverk-v<version>-linux-x86_64.rpm`) with `release/linux/linux-build.json`, which records the version, the commit and the SHA-256 of each package, and signs that file with your SSH key (`ssh-keygen -Y sign -n riggverk-linux-build`, giving `linux-build.json.sig`; ssh-keygen asks for the key's passphrase unless ssh-agent holds it). The key is `~/.ssh/id_ed25519` unless `--key FILE` names another (with ssh-agent, the `.pub` file is enough). Before the build it checks that the public key is listed in `scripts/linux-build-signers`, and after signing that the signature verifies against that file. It builds and signs in a temporary folder and replaces `release/linux/` only after that check passes, so a failed or cancelled signing keeps the build that was there. It needs no updater key and tags or releases nothing.

Last, it uploads the five files of `release/linux/` (the three packages, `linux-build.json` and `linux-build.json.sig`) as the **build candidate** `linux-candidate-v<version>`: a draft prerelease targeting the release commit. A draft creates no tag, is visible only to people with write access to the repository, and is never the latest release, so installed apps never see it. Building the same version again deletes the old candidate and uploads the new one. If the upload fails, `release/linux/` still holds the build: run `build-linux` again, or copy the folder as below.

`scripts/linux-build-signers` lists who may build the Linux packages, in ssh-keygen's allowed_signers format (`<github-login> namespaces="riggverk-linux-build" <key-type> <public-key>`). Add or remove a key only in a reviewed pull request, since `publish` signs any AppImage whose stamp a listed key signed.

#### The build candidate

Nothing has to be copied: `publish` downloads the candidate when the Mac's checkout has no `release/linux/`. The candidate needs no trust of its own; the attestation of each package, or the signature on `linux-build.json`, not the route, shows the files are the ones built from this commit. A `release/linux/` copied to the Mac by hand (`scp -r release/linux mac:<checkout>/release/`, `linux-build.json.sig` included) still works and takes precedence over the candidate. Before installing it anywhere, the packages can be tried on Linux as in [APP_RELEASE_SMOKE.md](./APP_RELEASE_SMOKE.md#linux-packages).

### 4. Publish

On the Mac, on the same `main`:

```bash
./scripts/release.sh publish --dry-run
./scripts/release.sh publish
```

`publish` checks that the version files agree, that it is newer than the latest release, that `release-notes/<version>.md` exists and the bundled notes match it, that neither the tag nor the GitHub release exists, that `node_modules` is what `package-lock.json` locks (each package's version, tarball and integrity hash in `node_modules/.package-lock.json`, npm's own record; run `npm ci` otherwise; the installed files are not read here, so before the build `publish` runs `npm ci` itself, which puts every package back from its locked tarball and needs the npm cache or the network), that `resources/default-workspace` holds no file git ignores (the build bundles that folder from disk; it names the files), and that `main` ends with the release pull request and nothing landed on `main` after the release commit, whether merged meanwhile or brought into the release branch by updating it from `main` (`--allow-newer` skips the two `main` checks; use it only when you know the notes cover what was merged since), and that `release/linux/` (when it is missing: the files of the build candidate `linux-candidate-v<version>`, the three packages, the stamp and its signature when there is one, downloaded by name with `gh release download`; nothing else in the candidate is taken) holds the three Linux packages of this version, built from this very commit and unchanged since (`linux-build.json`), and that they come from a build it trusts, checked again just before the AppImage is signed: when the stamp has a signature (`linux-build.json.sig`), it must be valid and from a key in `scripts/linux-build-signers` (`ssh-keygen -Y verify -n riggverk-linux-build`); when it has none, each package must have an attestation from the workflow, run at this commit on a GitHub-hosted runner (`gh attestation verify --signer-workflow <repository>/.github/workflows/linux-release-build.yml --source-digest <commit> --deny-self-hosted-runners`). A signature that is there and fails is not rescued by an attestation. Packages changed or replaced on the way to the Mac are refused, whether or not the stamp was rewritten to match. A candidate that passes becomes `release/linux/` (a dry run downloads and checks it, then removes the download); one that fails, such as a candidate built from an earlier commit, is removed again so it cannot shadow a rebuilt one: build it again on this commit. `--no-linux` releases macOS alone; installed Linux apps then fail their update check ("Could not check for a new version", since `latest.json` has no `linux-x86_64` entry) until a release that has Linux packages. Then it builds with `npm run tauri build -- --target universal-apple-darwin --bundles app,dmg -- --locked` (stdin from `/dev/null`, and an `actool` shim first on `PATH` that gives the real `actool` `/dev/null` too: the Tauri CLI hands its children a pipe as stdin, on which `actool` fails with "Bad file descriptor"), checks the bundle reports the version and that its binary holds both `arm64` and `x86_64` (`lipo -archs`), and verifies the ad hoc signature the bundler made (`signingIdentity: "-"` in `src-tauri/tauri.macos.conf.json`; `codesign --verify --deep --strict`, `Signature=adhoc`). The app is signed before the disk image is made and never re-signed, so the zip and the disk image carry the same bytes. Then it:

`publish` builds in a new, empty folder of its own, below its temporary folder, and removes it when it ends. It never reads `src-tauri/target` or an inherited `CARGO_TARGET_DIR`: git ignores that folder, so the clean-tree check does not cover it, and cargo links a compiled dependency it finds there without reading the source again. Every publish is therefore a full universal build, which takes longer than a build in a warm folder.

- zips the app with `ditto -c -k --keepParent` as `release/Riggverk-v<version>-macOS.zip` and checks that the signature survives the zip;
- puts the Riggverk volume icon on the bundler's disk image (the bundler cannot take one) and writes it as `release/Riggverk-v<version>-macOS.dmg`, then runs `hdiutil verify`, mounts it read-only and checks the app's signature and architectures, the Applications link and the volume icon;
- writes `release/SHA256SUMS` (`shasum -a 256` of the disk image, the zip and the three Linux packages, by file name);
- creates the annotated tag `v<version>`, pushes it and runs `gh release create v<version> <dmg> <zip> <AppImage> <deb> <rpm> SHA256SUMS --notes-file release-notes/<version>.md`;
- with Linux packages, deletes the build candidate once the release is published, also when `release/linux/` was copied by hand or kept from an earlier, failed run. If that delete fails, it warns and prints `gh release delete linux-candidate-v<version> --yes`, since the release is already out. `--dry-run` never deletes the candidate.

It prints the release URL. It does not rerun `release-check.sh`; `prepare` did.

The disk image art (a 660x400 graphite window with its @2x, the rune and wordmark top left, one silver arrow from the app to Applications, and the volume icon: the rune on a square graphite plate) is rendered from `assets/icon-source.svg` by `scripts/render-macos-rune-icons.swift` through `scripts/prepare-macos-app-icon.sh`, the build's `beforeBundleCommand`, into the ignored `src-tauri/macos/dmg/`. `release-check.sh` renders it too and checks the layout in `tauri.macos.conf.json` against it.

The app is not notarized (there is no Apple Developer ID yet). Users open the disk image and drag Riggverk to Applications (or unzip the zip and move the app there). On first launch macOS says it cannot verify the app: open System Settings, Privacy & Security, and choose Open Anyway. The **Install** section of every release says so, says how to run the AppImage and install the deb or rpm, and names `SHA256SUMS` for checking a download (`shasum -a 256 -c SHA256SUMS --ignore-missing` on macOS, `sha256sum -c SHA256SUMS --ignore-missing` on Linux, in the download folder). The deb and rpm are not GPG-signed and there is no apt or dnf repository: users install the downloaded file.

### Rollback

If `publish` stops before the release is public (after the tag or the draft release was made), it prints the commands that clear them. Run them and publish again (the version in `main` is already bumped, so nothing else changes):

```bash
gh release delete v<version> --cleanup-tag --yes   # the draft release and the remote tag
git tag -d v<version>                              # the local tag
./scripts/release.sh publish
```

`release/linux/` and the build candidate stay valid for the retry as long as `main` has not moved. If a fix had to be merged, build the Linux packages again on the new commit (which replaces the candidate) and remove the Mac's `release/linux/`, or copy the new one over.

A published release cannot be redone. With immutable releases on (see Turning on updates), its files and its tag are locked, and deleting the release does not free the tag name: `v<version>` can never be published again. Fix forward: merge the fix and prepare the next version. If the published build must not be installed at all, delete the release with `gh release delete v<version> --yes`; `releases/latest` then answers with the release before it, so installed apps are no longer offered the bad one.

A typo in the notes of a published release needs no rollback, and immutable releases allow it: `gh release edit v<version> --notes-file release-notes/<version>.md`. If the build is wrong and the release is not public yet, fix it in a pull request and publish with `--allow-newer`.

## Turning on updates

The app can update itself (Tauri's updater with a static `latest.json` on GitHub Releases), and it is on: `plugins.updater` in `src-tauri/tauri.conf.json` is the switch. Without that block the app has no updater, no menu item, no update card and makes no network request, and `publish` makes no updater files. The design: the user is asked once ("Check daily" or "Not now"; nothing is requested before the answer), a new version is named in the sidebar foot, its review shows the notes, and one click, Download and restart, installs exactly that version after settling unsaved work. Nothing installs in the background, and older versions are never installed.

Updates need public release files: the app fetches `https://github.com/hugrverk/riggverk/releases/latest/download/latest.json` without credentials, which a private repository answers with 404. They were turned on the day the repository went public, with these steps; repeat them if the key is ever replaced:

1. **Make the signing key** (once, on the release Mac; never in the repository, never in CI):

   ```bash
   npm run tauri signer generate -- -w ~/.tauri/riggverk-updater.key   # asks for a password; use a long one
   ```

   It writes the private key `~/.tauri/riggverk-updater.key` and the public key `~/.tauri/riggverk-updater.key.pub`.
2. **Keep the key safe.** Store the private key and its password in the login Keychain, where `publish` reads them. Do not paste the key at the `-w` prompt: the prompt is reported to cut values at 128 bytes, and the key is longer. `security -i` reads it from standard input, so it never appears in a process list:

   ```bash
   printf 'add-generic-password -U -s riggverk-updater-key -a %s -T "" -w "%s"\n' "$USER" "$(cat ~/.tauri/riggverk-updater.key)" | security -i
   security add-generic-password -U -s riggverk-updater-password -a "$USER" -T "" -w   # prompts twice; ASCII, under 128 characters
   ```

   `-T ""` trusts no program, so macOS asks before each read: choose Allow, never Always Allow, or any process of your user could read the key silently. Before deleting anything, check that both items work. This signs a scratch file and prints only `SIGNED` or `FAILED`:

   ```bash
   ( export TAURI_SIGNING_PRIVATE_KEY="$(security find-generic-password -s riggverk-updater-key -w)" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(security find-generic-password -s riggverk-updater-password -w)"; f="$(mktemp)"; npm run -s tauri signer sign -- "$f" >/dev/null 2>&1 && echo SIGNED || echo FAILED; rm -f "$f" "$f.sig" )
   ```

   Make an encrypted offline backup of the key file and its password too (for example an encrypted disk image on a USB stick kept elsewhere), then delete `~/.tauri/riggverk-updater.key` so no other copy stays on the Mac. A lost key means installed apps can never be updated again: every later release would have to be installed by hand. A leaked key lets someone sign an update, so it is never printed, committed, pasted anywhere or exported into a shell.
3. **Set the public key and endpoint** in `src-tauri/tauri.conf.json`, as a top-level `plugins` block (one switch: the app and `release.sh` both read it):

   ```json
   "plugins": {
     "updater": {
       "pubkey": "<the one line in ~/.tauri/riggverk-updater.key.pub>",
       "endpoints": ["https://github.com/hugrverk/riggverk/releases/latest/download/latest.json"],
       "requireSignedVersion": true
     }
   }
   ```

   The app treats anything weaker (no `requireSignedVersion`, `allowDowngrades`, a `dangerous*` option, plain HTTP) as off, and `release_tools.py updater-config` also refuses another endpoint shape. Merge it through a normal pull request; it ships with the next release.
4. **Make the repository public**, and turn on immutable releases (Settings, General, Releases) so a published release's files cannot be swapped.
5. **Update docs/SECURITY_MODEL.md** (Core principles and "App updates") for updates on, in the same pull request as step 3.
6. **Publish.** The `plugins.updater` block is the switch: with it, `publish` needs both Keychain items from step 2 and stops before building when either is missing or cannot be read (a release without `latest.json` never reaches installed apps). It reads them itself (`security find-generic-password -s riggverk-updater-key -w`, and `riggverk-updater-password`) and hands them, as `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, to the environment of the one `tauri build` and nothing else: no other step, `git`, `gh` or Python helper sees them, they are never printed (not even under `bash -x`) and never written to a file. The one other program that gets them is the signer of the Linux AppImage (`npm run tauri -- signer sign --app-version <version>`), started the same way, so the key never leaves the Mac and the Linux machine never needs it. Never export them in your shell: `publish` refuses to run while either is set there, because every program started from that shell, an agent CLI included, would inherit them.

   ```bash
   ./scripts/release.sh publish --dry-run   # says "updates: on (signing key: in the Keychain; latest.json for hugrverk/riggverk)"
   ./scripts/release.sh publish
   ```

   The build is the only step that sees the key, but within it every build script runs with it (npm scripts, Cargo build scripts and proc-macros of the locked dependencies). With the key, `publish` also builds the signed updater archive (`createUpdaterArtifacts`; the bundler signs it for the version, so `requireSignedVersion` holds), checks the app inside it, signs the Linux AppImage for the version (`Riggverk-v<version>-linux-x86_64.AppImage.sig`; `--app-version` binds it as the bundler binds its own), writes `release/latest.json` (`release_tools.py updater-manifest`: both `darwin-aarch64` and `darwin-x86_64` point at the universal `Riggverk-v<version>-macOS.app.tar.gz`, `linux-x86_64` and `linux-x86_64-appimage` at the AppImage, each signature checked against the key id of the public key, with the notes minus the Install section), adds the archive to `SHA256SUMS`, creates the release as a draft with every file, checks that every file is there, and only then publishes it as the latest release, so `latest.json` never points at a missing file.

The first release with the block is still installed by hand; the ones after it reach installed apps. A broken release is fixed with a newer version: the app never installs an older one, and there is no remote switch to stop a published update.

Until the app is notarized (Apple Developer ID), an update is still ad hoc signed: the update itself needs no Open Anyway (the app downloads it, so it carries no quarantine flag), but macOS may ask for folder or automation permissions again after it, because each ad hoc build counts as a new app. An app run from the disk image or straight from Downloads (App Translocation) cannot be replaced; the review says "Move Riggverk to Applications first". Nor can an app that this user cannot change, or whose folder this user cannot write, such as one an administrator installed in `/Applications` for a standard account: the plugin would move the new version into place with administrator rights, so the app refuses before the download and the review says "Your account cannot change Riggverk or the folder it is in". An app in a folder another account can write, such as the Mac's Shared folder, is refused too, and the review says to move it to Applications or to a folder of your own. The app never asks for an administrator password.

On Linux only the AppImage updates itself: the updater moves the running AppImage into a temporary folder and writes the new one at its path, so its folder must belong to the user, be writable by the user and by no one else (the user's private group aside); `/tmp` and other shared folders are refused (the review says "Move the Riggverk AppImage to a folder of your own that only you can write to" otherwise). A deb or rpm install belongs to the package manager. The plugin could install those through `pkexec`, `zenity` or a terminal `sudo`, but Riggverk never asks for an administrator password: such an install finds the new version (the updater falls back from `linux-x86_64-deb` to `linux-x86_64`), shows its notes and says to download the new package from the release page, and Download and restart stays off.

To try the update UI without a release: `npm run dev`, then `http://localhost:1420/?mock=update`.

## Backend runtime smoke

```bash
./scripts/smoke-tauri-runtime.sh
```

Isolated temp `HOME` and workspace path; exercises the Rust command handlers the app calls (status, diagnostics, OpenCode and Cursor health). `release-check.sh` already runs it. It does not automate the webview.

## Browser-only checks

`npm run dev` then `http://localhost:1420/?mock=<scenario>` renders the UI against `src/dev/mockBackend.ts` (scenarios `default`, `conflict`, `fresh`, `error`, `empty`, and `update` for a build with app updates on and a new version on offer). Use it for layout and keyboard checks. It has no Tauri backend, so it cannot prove filesystem behavior.

## Manual GUI smoke

Before sharing a build, run [APP_RELEASE_SMOKE.md](./APP_RELEASE_SMOKE.md) in the real Tauri app with an isolated `HOME`, `RIGGVERK_WORKSPACE_PATH`, and `RIGGVERK_BACKUP_DIR`. It covers, in order of risk:

- Install review: `u`, plan table, `n` cancels with nothing written, `y` applies, target switches gate the plan.
- Decisions: Compare, Merge in updates, Keep mine, Use Riggverk's version and defaults.
- Undo (`z`), History and uninstall with recovery.
- Overview, agent pages, Library and Settings on both themes.
- Keyboard layer, fixed digits, Tab order and focus ring, help overlay, command line.

Sidebar order is Overview, the enabled agents, History, Library, Settings; the digits are `1`, `2`-`5`, `6`, `7`, `8`.

## Installing a local build

The app bundle is `Riggverk.app` (executable `riggverk`, identifier `se.hugrverk.riggverk`).

1. Build: `npm run tauri build -- --bundles app -- --locked` (this Mac's architecture only; add `--target universal-apple-darwin` for the universal app, which lands under `src-tauri/target/universal-apple-darwin/release/bundle/`). With `--bundles app,dmg` the bundler also makes a disk image with the Riggverk background but its default volume icon; only `release.sh publish` adds the Riggverk one.
2. Install: `ditto "src-tauri/target/release/bundle/macos/Riggverk.app" /Applications/Riggverk.app`.
3. Launch Riggverk.

The bundle is ad-hoc signed and not notarized, so Gatekeeper and any folder-access prompts apply as for any local build.

For installs that predate the rename, see [Upgrading from earlier versions](../README.md#upgrading-from-earlier-versions) in the README and [App data move](#app-data-move) below.

Releases are built and zipped by `scripts/release.sh publish` (see [Cutting a release](#cutting-a-release)); name any other manual zip `Riggverk-v<version>-<channel>-macOS.zip`.

On Linux, `scripts/linux-build.sh` builds the committed `HEAD` (a clean tree) into `release/linux-build/` in the same container `build-linux` uses: the AppImage, deb and rpm under the bundler's names. It keeps crates and npm packages in the podman volumes `riggverk-linux-cargo-registry` and `riggverk-linux-npm-cache` between runs (a `riggverk-linux-tauri-cache` volume from an earlier version is no longer used and can be removed); `--no-cache-volumes` mounts none, as `build-linux` does. A plain `npm run tauri build` on the host also works but links against the host's glibc, so its packages may not start on older distributions.

## App data move

The first launch of a build with the move renames the app data directory (`settings.json`, the OpenCode model override, `backups/`) from `ai.agentworkspace.app` to `se.hugrverk.riggverk`, next to it: `~/Library/Application Support` on macOS, `${XDG_CONFIG_HOME:-~/.config}` on Linux, `%APPDATA%` on Windows. It is one atomic rename of the whole directory, so contents, modes, and modification times (which order the backup list) are unchanged, and no second copy of an in-flight setup transaction exists. The app adds `.migrated-from.json` (old and new path, app version, time) to it. Nothing is deleted.

- It runs on every launch that runs the app's setup, including `npm run tauri dev`. Do not start a development build with your real home until you are ready for the real data to move.
- Quit the old `Agent Workspace` first. An old app that writes during the move can leave a partial old directory, and afterwards it starts from defaults in a new old-named directory that Riggverk ignores.
- If `se.hugrverk.riggverk` already exists it wins and the old directory is left untouched; the two are never merged. An empty one is replaced.
- An old path that is a symlink or not a directory is not moved or followed. Settings shows a warning once.
- If the move fails, the app stops at startup with an error naming both paths and the old directory stays in place. Fix the cause (another running copy, permissions) and start the app again.

To keep a copy before the first launch (macOS): `ditto "$HOME/Library/Application Support/ai.agentworkspace.app" "$HOME/riggverk-appdata-copy"`.

To undo the move, quit Riggverk and rename the directory back, then use the old app:

```sh
# macOS
mv "$HOME/Library/Application Support/se.hugrverk.riggverk" "$HOME/Library/Application Support/ai.agentworkspace.app"
# Linux
mv "${XDG_CONFIG_HOME:-$HOME/.config}/se.hugrverk.riggverk" "${XDG_CONFIG_HOME:-$HOME/.config}/ai.agentworkspace.app"
# Windows (PowerShell)
Move-Item "$env:APPDATA\se.hugrverk.riggverk" "$env:APPDATA\ai.agentworkspace.app"
```

Launching Riggverk again moves it forward again, replacing the leftover `.migrated-from.json`.

## Remaining limits

- The release check does not replace webview smoke for view wiring, install behavior in an installed bundle, or native open and folder-picker behavior.
- Native UI automation is not wired; Vite-only browser tools lack `invoke`.
- `RIGGVERK_WORKSPACE_PATH` and `RIGGVERK_BACKUP_DIR` are part of the established workspace contract and are honored in release builds; the earlier names `AGENT_WORKSPACE_PATH` and `AGENT_WORKSPACE_BACKUP_DIR` still work as aliases.
