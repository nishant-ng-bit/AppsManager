# Contributing to AppsManager

A useful report can be as small as one unexpected row in the demo. Include the version, the steps you took and what you expected. Use fictional examples and redact local paths, account names, services and inventories. See [SECURITY.md](SECURITY.md) for confidential reports.

## Run the interface

Install Node.js 22 with npm. Run these commands from the repository root, then open the local address Vite prints.

```sh
npm ci
npm run demo
npm run dev
```

The demo generator preserves any existing `public/fixture.json`. If you generated a real scan, move that file outside the checkout before sharing your screen. Never commit a local inventory or a screenshot of it.

## Native development

Use Ubuntu 24.04, a current stable Rust toolchain and the following development packages.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev librsvg2-dev desktop-file-utils pkexec dpkg-dev
npm ci
npm run app
```

The Rust workspace contains a headless inventory and safety engine in `core/` and a Tauri application in `src-tauri/`. The React UI lives in `src/`. Keep command construction and authorization in Rust. A frontend request should refer to an item or plan by ID.

## Checks

```sh
npm run build
npm run build:demo
CHROMIUM=/usr/bin/google-chrome npm run test:ui
cargo test --locked --workspace
```

Set `CHROMIUM` to a local Chrome or Chromium binary. The tests use sample entries, intercept browser requests and exercise native controls with a simulated IPC bridge. They print a temporary screenshot directory. For the public preview, publish only the generated `demo-dist/` from a clean checkout. The desktop build excludes the preview fixture.

Use synthetic metadata for parser tests. Verify protected cases and cancellations when changing an action. Test installations, removals and service changes only in a disposable environment.

## Build the Ubuntu package

```sh
npm run build
cargo build --locked --release -p appsmanager --features custom-protocol
./scripts/package-deb.sh
```

The script stages a desktop entry and icons, derives library dependencies from the compiled binary and verifies the extracted executable. Find the package and checksum in `package/`. The release workflow builds on Ubuntu 24.04 and checks startup on a virtual display.

## Per-user install

For a local build run `./run.sh --install-desktop`. After pulling new source, close the app and run `./run.sh --update` from the trusted checkout. Both commands build locally.

The per-user launcher is `~/.local/bin/appsmanager`. Its files live in `~/.local/share/appsmanager`. The menu entry at `~/.local/share/applications/org.appsmanager.AppsManager.desktop` takes priority over the system entry. If both installations exist, launch the packaged version explicitly with `/usr/bin/appsmanager`.
