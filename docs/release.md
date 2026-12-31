# Releasing AuthorAssist

## What a release ships

| Platform | Package | State |
| --- | --- | --- |
| Linux | `.deb` (Debian, Ubuntu) and `.rpm` (Fedora, openSUSE) | Built by `release.yml` |
| Windows | NSIS installer | Not yet |
| Android (Chrome OS, phones) | Play Store `.aab` | Not yet |

Linux ships no AppImage. An AppImage bundles WebKitGTK and its GPU libraries, and those do not match the host's kernel graphics driver. The `.deb` and `.rpm` depend on the distro's own `libwebkit2gtk-4.1` and `libgtk-3`, so the package manager installs a WebKit built for that system's drivers.

The package is named `author-assist` (Tauri derives it from `productName`) and provides `authorassist`, so `apt install authorassist` and `dnf install authorassist` also work once a repository serves it (#349). It installs:

| Path | What |
| --- | --- |
| `/usr/bin/authorassist` | The app (symbols stripped) |
| `/usr/bin/authorassist-mcp` | The MCP bridge ([`mcp.md`](mcp.md)) |
| `/usr/share/applications/AuthorAssist.desktop` | Launcher, from `apps/desktop/src-tauri/linux/authorassist.desktop` |
| `/usr/share/metainfo/io.authorassist.desktop.metainfo.xml` | AppStream entry for GNOME Software and KDE Discover |
| `/usr/share/icons/hicolor/{32x32,64x64,128x128,256x256,512x512}/apps/authorassist.png` | Icons |
| `.deb`: `/usr/share/doc/author-assist/{copyright,changelog.gz,THIRD-PARTY-NOTICES.txt.gz}` | License, changelog, third-party notices |
| `.rpm`: `/usr/share/licenses/author-assist/{LICENSE,THIRD-PARTY-NOTICES.txt}` | License and third-party notices |

The packages are not signed yet (#349). `SHA256SUMS` sits beside them on the release.

### Supported distros

Release packages are built on Ubuntu 24.04, so they need glibc 2.39 and WebKitGTK 4.1: Ubuntu 24.04, Debian 13, Fedora 42, openSUSE Tumbleweed, and newer. Ubuntu 22.04 and Debian 12 are not supported (decided 2026-12-02: 24.04 is the oldest runner the release job builds on). The packages declare `libc6 (>= 2.39)` / `libc.so.6(GLIBC_2.39)`, so an older system refuses the install instead of installing an app that cannot start. A package built on a newer distro needs that distro's glibc, so build release packages with `scripts/build-linux-packages.sh`, not on the host.

### Third-party notices

`scripts/bundle-notices.mjs` runs before bundling (`build.beforeBundleCommand`). It lists every Rust crate compiled into the two binaries and every npm package outside `devDependencies`, with each license text. A package that publishes no license file gets the standard text of the license it declares, with its listed authors as copyright holders; where it offers a choice, MIT is taken first. The script fails when a package has neither a license file nor a license it can supply. It also writes the Debian `copyright` file and a changelog entry from the commits since the previous tag. Output goes to `apps/desktop/src-tauri/gen/bundle/` (ignored by git).

The `.deb` Maintainer field and the changelog trailer come from `authors` in `apps/desktop/src-tauri/Cargo.toml`.

## NVIDIA

WebKitGTK's DMA-BUF renderer shows a blank window on NVIDIA's proprietary driver. When `/proc/driver/nvidia/version` exists, the app sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` before it starts (`apps/desktop/src-tauri/src/linux_gpu.rs`). If you have set `WEBKIT_DISABLE_DMABUF_RENDERER` or `WEBKIT_DMABUF_RENDERER_DISABLE_GBM` yourself, the app leaves both alone.

## App icon

`apps/desktop/src-tauri/icons/app-icon.svg` is the only icon source. After editing it, run `scripts/generate-icons.sh`. The script writes the Linux PNGs (32, 64, 128, 256, 512), the Windows `.ico` and Store logos, the macOS `.icns`, the web favicon, and the Android launcher icons. For Android it derives an adaptive icon from the same SVG: the background square at full bleed, plus the letters and quill scaled into the 66% safe zone so that circle and squircle masks don't clip them. Commit the regenerated files with the SVG.

## Cutting a release

1. Set the same version in `Cargo.toml` (`[workspace.package]`), `package.json`, `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json`, and add a `<release>` for it at the top of `apps/desktop/src-tauri/linux/io.authorassist.desktop.metainfo.xml`. Run `node scripts/check-release-version.mjs` to confirm they agree.
2. Merge that to `main`.
3. Tag `main` as `vX.Y.Z` and push the tag.

`release.yml` then runs two jobs side by side:

- `validate` runs the ignored profile tests and the editor profile.
- `linux-packages` runs directly on a GitHub-hosted Ubuntu 24.04 runner and restores no build cache. It checks that the tag matches the manifests, builds the `.deb` and `.rpm` with `umask 022`, checks that each one contains the MCP bridge and the license files, and keeps both with `SHA256SUMS` as the `linux-packages` workflow artifact.

`publish` creates the GitHub Release with those files only after both jobs pass. When a job fails, nothing is published. Fix the problem and re-run the workflow; a re-run replaces the files on an existing release.

A manual run (`workflow_dispatch`) builds and checks the packages and keeps them as the workflow artifact, without a release.

## Building packages locally

```sh
scripts/build-linux-packages.sh
```

This builds in an Ubuntu 24.04 container, the same distro as the release job (`scripts/linux-packages.Dockerfile`), as your user, and writes to `${CARGO_TARGET_DIR:-target}/linux-noble/release/bundle/{deb,rpm}/`. Set `OUT_DIR` to put it elsewhere. Follow the cargo rules in `AGENTS.md`: one cargo at a time, `CARGO_BUILD_JOBS=2`.

A quick host build (`umask 022; scripts/stage-mcp-bridge.sh && npm run tauri -w authorassist-desktop -- build --bundles deb,rpm --config src-tauri/tauri.mcp.conf.json`) works for trying the app, but its packages need the host's glibc.

## Testing the packages locally

`scripts/test-linux-packages.sh` installs the built `.deb` and `.rpm` in clean Docker containers: Ubuntu 24.04 and 26.04, Debian 13, Fedora 42 and 43, and openSUSE Tumbleweed. It is a local check and does not run in CI. Run it before each release tag. In each container it:

1. Installs the package with that distro's package manager, which catches missing or misnamed dependencies.
2. Checks the binaries, the `.desktop` entry, the icons, the AppStream file, the license files, `Provides: authorassist`, and that no installed file is group- or world-writable.
3. Runs `ldd`, which catches a missing library or a glibc that is too old.
4. Runs `authorassist git-askpass`, which loads every linked library and exits without opening a window. No display or GPU is involved.
5. Checks that `authorassist-mcp` exits quickly with "Open AuthorAssist and the universe first".
6. Uninstalls the package and checks that nothing is left behind.

It also lints both packages: `lint:deb` runs `lintian --pedantic`, `desktop-file-validate`, and `appstreamcli validate` in Debian 13 and checks the binaries are stripped; `lint:rpm` runs `rpmlint` in Fedora 43. An error or warning fails unless it is in the allowlist at the top of the script, where each entry says why it is accepted.

```sh
B=target/linux-noble/release/bundle
BUNDLE_DIR=$B scripts/test-linux-packages.sh                     # every image, then lint
BUNDLE_DIR=$B scripts/test-linux-packages.sh fedora:43           # some images
BUNDLE_DIR=$B scripts/test-linux-packages.sh lint:deb lint:rpm   # lint only
```

Logs go to `<bundle>/install-test/`. Set `ENGINE=podman` to use Podman instead of Docker.

### Container limits

Both container scripts source `scripts/lib/container-limits.sh`, so a build or test cannot starve the desktop. An unthrottled install test unpacks hundreds of packages, and on a slow disk that can push `systemd-oomd` past its memory-pressure limit, which ends the desktop session.

- Install tests get 2 GiB of memory and the build gets 6 GiB, with no swap; 2 CPUs at low CPU weight; disk writes capped at 30 MB/s and reads at 60 MB/s on Docker's data disk.
- Before each container, the script waits until no `cargo`/`rustc` is running and memory and I/O pressure (`/proc/pressure`) are below 10%. It gives up after 30 minutes.
- Installs skip recommended packages. The test checks declared dependencies.
- Override with `CONTAINER_MEMORY`, `CONTAINER_CPUS`, `CONTAINER_WRITE_BPS`, `CONTAINER_READ_BPS`, `QUIET_MAX_PRESSURE`, and `QUIET_TIMEOUT`.

`scripts/normalize-bundle-modes.sh` removes group and other write permission from the packaged source files before every build, because Tauri's rpm writer copies each file's mode into the package.
