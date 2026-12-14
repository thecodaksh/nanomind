> **Superseded — do not copy these workflows as-is.** They target three operating
> systems (ADR-002 makes v1 Windows-only), use `npm ci` although this repo uses
> Bun, call `dtolnay/rust-action` (the action is `dtolnay/rust-toolchain`), and
> never build or stage the `llama-server` sidecar that `externalBin` requires.
> The maintained workflows are `.github/workflows/ci.yml` and
> `.github/workflows/release.yml`; installer signing and an updater are still not
> configured.

He ghya **GitHub Actions CI/CD workflow**. Mi don files deto: ek **Release** sathi (build + publish) ani ek **Test** sathi (CI checks).

### 1. `release.yml`
```yaml
name: Release NanoMind

on:
  push:
    tags:
      - 'v*'
  workflow_dispatch:

env:
  CARGO_INCREMENTAL: 0
  CARGO_NET_RETRY: 10

jobs:
  build-windows:
    runs-on: windows-latest
    steps:
      - name: Checkout
        uses: actions/checkout@v4

      - name: Install Rust
        uses: dtolnay/rust-action@v1
        with:
          toolchain: stable
          targets: x86_64-pc-windows-msvc, aarch64-pc-windows-msvc

      - name: Install Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20
          cache: 'npm'

      - name: Install frontend deps
        run: npm ci

      - name: Build frontend
        run: npm run build

      - name: Build Tauri (x86_64)
        run: cargo tauri build --release --target x86_64-pc-windows-msvc

      - name: Build Tauri (ARM64)
        run: cargo tauri build --release --target aarch64-pc-windows-msvc

      - name: Upload artifacts
        uses: actions/upload-artifact@v4
        with:
          name: windows-artifacts
          path: |
            src-tauri/target/release/bundle/*/
            src-frontend/dist/

  build-macos:
    runs-on: macos-latest
    steps:
      - name: Checkout
        uses: actions/checkout@v4

      - name: Install Rust
        uses: dtolnay/rust-action@v1
        with:
          toolchain: stable
          targets: x86_64-apple-darwin, aarch64-apple-darwin

      - name: Install Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20
          cache: 'npm'

      - name: Install deps
        run: npm ci

      - name: Build frontend
        run: npm run build

      - name: Build Tauri (x86_64)
        run: cargo tauri build --release --target x86_64-apple-darwin

      - name: Build Tauri (ARM64)
        run: cargo tauri build --release --target aarch64-apple-darwin

      - name: Upload artifacts
        uses: actions/upload-artifact@v4
        with:
          name: macos-artifacts
          path: |
            src-tauri/target/release/bundle/*/
            src-frontend/dist/

  build-linux:
    runs-on: ubuntu-latest
    steps:
      - name: Checkout
        uses: actions/checkout@v4

      - name: Install Rust
        uses: dtolnay/rust-action@v1
        with:
          toolchain: stable
          targets: x86_64-unknown-linux-gnu

      - name: Install Node.js
        uses: actions/setup-node@v4
        with:
          node-version: 20
          cache: 'npm'

      - name: Install system deps
        run: |
          sudo apt-get update
          sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential libssl-dev

      - name: Install deps
        run: npm ci

      - name: Build frontend
        run: npm run build

      - name: Build Tauri
        run: cargo tauri build --release --target x86_64-unknown-linux-gnu

      - name: Upload artifacts
        uses: actions/upload-artifact@v4
        with:
          name: linux-artifacts
          path: |
            src-tauri/target/release/bundle/*/
            src-frontend/dist/

  release:
    needs: [build-windows, build-macos, build-linux]
    runs-on: ubuntu-latest
    steps:
      - name: Download all artifacts
        uses: actions/download-artifact@v4
        with:
          path: artifacts/

      - name: Create Release
        uses: softprops/action-gh-release@v1
        with:
          files: |
            artifacts/*/NanoMind*.exe
            artifacts/*/NanoMind*.dmg
            artifacts/*/NanoMind*.deb
          generate_release_notes: true
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

### 2. `test.yml`
```yaml
name: Test NanoMind

on:
  push:
    branches: [ main, develop ]
  pull_request:
    branches: [ main ]

jobs:
  test-rust:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-action@v1
        with:
          toolchain: stable
      - name: Run cargo fmt
        run: cargo fmt -- --check
      - name: Run cargo clippy
        run: cargo clippy --all-targets --all-features -- -D warnings
      - name: Run cargo test
        run: cargo test

  test-frontend:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: 20
          cache: 'npm'
      - run: npm ci
      - run: npm run build
      - run: npm run lint
```

### Important Notes:
- **Windows Code Signing:** `windows-latest` var build kelyavar `.exe` la **code signing certificate** lagel, nahitar Windows SmartScreen block karel. `signtool` action add karu shakta.
- **Python Backend:** CI madhe Python backend separately test karaycha asel tar `test-python.yml` add kara.
- **Cache:** `npm ci` ani `cargo` dependencies cache karayla `actions/cache` vapara for faster builds.
- **Secrets:** `GITHUB_TOKEN` automatically available asto. Custom signing sathi `CERTIFICATE_BASE64` secret add kara.

He files `.github/workflows/` madhe theva. AI IDE la he dile tar to exact CI/CD generate karu shakto. Ajun kahi missing vatat ka?