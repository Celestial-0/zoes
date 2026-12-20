# Zoes ships as a notarized universal DMG on GitHub Releases and dl.zoes.dev, and updates through Sparkle

Users download `Zoes.dmg` from a landing page whose button points at `zoes.dev/download/mac`, which redirects to `dl.zoes.dev/latest/Zoes.dmg`, a Cloudflare R2 bucket behind Cloudflare's cache. One script, `scripts/release-mac.sh`, builds a universal (arm64 + x86_64) `Anywhere.app`, signs it with a Developer ID under the hardened runtime (no entitlements needed), notarizes and staples the DMG, signs the update with Sparkle's EdDSA key, writes `appcast.xml`, copies the DMG to R2 and uploads both to the release. It runs on the maintainer's Mac first and later unchanged in a tag-triggered GitHub Actions workflow, free for a public repo. Updates use Sparkle 2 (MIT) rather than a Zed-style updater of our own, because strangers' machines hit the cases Sparkle already handles: an app run from Downloads, /Applications without write access, a bad signature. The cost is a bundled framework and an `objc2` bridge.

`pocketd` ships inside the app as `Contents/Library/Helpers/AnywhereDaemon.app`, a bundle that reads "Zoes", so privacy prompts from its terminals say "Zoes" rather than "pocketd". The app registers it with `SMAppService.agent` on first launch, without a welcome screen; if the user turns it off in Login Items, the "Not starting?" state offers to open Login Items. This needs macOS 13. A moved or deleted app takes its daemon along, which a LaunchAgent plist with an absolute path would not.

Linux and Windows get an unsigned archive on the same release and on `dl.zoes.dev`, `Zoes-<os>-amd64`, holding `pocket-desktop` and `pocketd`; `scripts/release-desktop.sh` builds it and adds it once `release-mac.sh` has created the release. On first launch the app has that `pocketd` install itself as a systemd user unit or a Scheduled Task. Windows also gets `Zoes-windows-amd64-setup.exe`, a per-user Inno Setup installer (`scripts/zoes-setup.iss`) into `%LOCALAPPDATA%\Programs\Zoes`; Linux gets `zoes.dev/install.sh`, which unpacks the latest archive into `~/.local/share/zoes/Zoes` and links `~/.local/bin/zoes`. Both install at one fixed path, because the service and the app-menu entry point at the binary's real path. They update themselves from a signed manifest of their own (`crates/updater`); running the installer again still updates too. The Release workflow takes a version, tags the commit and dispatches both release workflows on the tag.

## Rules

- The git tag `vX.Y.Z` is the only version. The script injects it into `Info.plist` (`CFBundleShortVersionString` and `CFBundleVersion`), the app (`ANYWHERE_VERSION`) and `pocketd` (`-ldflags -X main.version`). Untagged builds say `dev`.
- One stable channel. A pre-release tag publishes a DMG but stays out of the appcast.
- Release notes are a `CHANGELOG.md` section, drafted from commit subjects since the last tag and edited before release. The script refuses a tag without one.
- The Sparkle private key lives outside the repo (1Password and a CI secret). Losing it strands every installed copy. It also signs the Linux and Windows manifests (`scripts/sign-update`), so it must be a 32-byte Ed25519 seed.
- Release assets are named `Zoes.*`. A build's bootstrap downloads its own release's assets, so older builds keep finding `Anywhere.*` in theirs.
- `SUFeedURL` is `…/releases/latest/download/appcast.xml` and never changes, since every shipped build has it baked in.
- Every release asset but `appcast.xml` also goes to the R2 bucket `zoes-downloads` (`dl.zoes.dev`) under `v<version>/`, through `scripts/upload-r2.sh`. The Mac release's files go up before its GitHub release exists, since the appcast's download links and a build's host installs point there; the desktop archives follow once it does. A stable release's DMG and desktop archives also go under `latest/` after its GitHub release. GitHub keeps every asset too, because older builds download from it. The bytes at a versioned URL never change.
- The release bucket has a 9 GB limit. Before each batch, `scripts/upload-r2.sh` counts the new files and the keys they replace. If the batch would exceed the limit, it removes the oldest versions first. It keeps `latest/`, the incoming release, GitHub's latest release and versions behind the current downloads and update manifests. Only files with matching sizes and SHA-256 digests on GitHub qualify. If there is too little verified space, the upload stops before deletion.
- The `zoes-downloads` Worker passes versioned requests to R2 and redirects missing assets to the same tag on GitHub. Deploy it once with `cd scripts/downloads && npx wrangler deploy` before the first cleanup. The uploader checks the redirect on a versioned `appcast.xml` before it deletes anything. The release credentials need list, read, write and delete access to this bucket. The AWS CLI must support `s3api put-object --if-none-match`.
- The runners take an exclusive lock on `.upload-lock` while they check space and upload. If a killed runner leaves the lock behind, confirm no publisher is running before removing that key and retrying.
- Release and Dev are separate apps that run side by side:

| | Release | Dev |
|---|---|---|
| Bundle ID | `dev.mingo.anywhere`, never renamed | `dev.mingo.anywhere.dev` |
| Name | Zoes | Zoes Dev |
| Daemon label | `dev.mingo.anywhere.pocketd` | `dev.mingo.anywhere.dev.pocketd` |
| Host service label | `dev.mingo.anywhere.host.pocketd` | `dev.mingo.anywhere.dev.host.pocketd` |
| Home | `~/.zoes` | `~/.zoes/dev` |
| Updates | Sparkle feed on macOS, `latest/Zoes-<target>.json` on Linux and Windows | none |

Builds before the move kept the home in `~/.coding-pocket` and `~/.coding-pocket-dev`. On macOS and Linux, pocketd moves the old home's files into the new one on its first start, holding the lock, and leaves a symlink at the old path, because running agents, holders and host services still use paths under it. Until the move is done, the old home stays the home everywhere. Windows keeps the old home: a symlink needs Developer Mode there, and the open lock file can't be renamed.

## Update flow

Sparkle checks at launch and every 6h, then downloads and verifies in the background without UI. When an update is ready, an arrow appears above Settings in the rail. Click the arrow and choose "Restart now" to install and relaunch. If you choose "Later" or ignore the arrow, the update installs when you quit. After a relaunch on a new version, the sidebar shows a dismissible "What's new in X" card. "Check for Updates…" in the app menu and in Settings uses Sparkle's standard dialogs. Failed automatic checks stay silent. The updated daemon takes over without interrupting anything (ADR 0005, ADR 0008), so there is no "chats still running, quit anyway?" prompt.

On Linux and Windows the app reads `dl.zoes.dev/latest/Zoes-<target>.json` at launch and as often as Settings says. The manifest gives the version, the file's `v<version>/` URL, its SHA-256 and a signature over target, version and digest, and only a stable release that is GitHub's latest publishes one. A newer release downloads and is verified in the background, then shows the same arrow. On Linux the archive unpacks beside the app's folder and swaps in at quit, or at once on "Restart to update"; pocketd sees its binary change and upgrades itself. On Windows, "Restart to update" asks first, because the setup restarts pocketd and closes its terminals; it then runs the setup silently, and the setup opens the app again. Only the copy the setup installed updates there.
