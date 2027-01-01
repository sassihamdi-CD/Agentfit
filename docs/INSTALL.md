# Installing AgentFit

AgentFit is a single static-ish Rust binary. It does not require a runtime,
database or administrator privileges for a user-local install.

> Platform status: the v0.3.0 Linux x86_64 artifact was tested on Ubuntu
> 24.04 but an independent compatibility test found that it requires GLIBC
> 2.39, so it does **not** run on Ubuntu 22.04 / Debian 12. The v0.3.1 release
> candidate changes Linux builds to Ubuntu 22.04 native x86_64 and ARM64
> runners and enforces a **GLIBC 2.35** maximum. This baseline is not considered
> released or supported until the tagged GitHub Actions workflow passes and
> the resulting artifacts are smoke-tested. Check the release notes for the
> verified platform matrix of the version you install.

## Quick install (Linux / macOS)

```bash
curl -fsSL https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.sh | bash
```

The script detects your OS/architecture, downloads the matching archive from
the GitHub Release, verifies it against `SHA256SUMS`, and installs to
`~/.local/bin/agentfit`. No `sudo` is used.

Pin a version or directory:

```bash
curl -fsSL https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.sh \
  | env AGENTFIT_VERSION=0.3.1 AGENTFIT_INSTALL_DIR="$HOME/bin" bash
```

## Windows (PowerShell)

```powershell
powershell -ExecutionPolicy Bypass -c "iwr https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.ps1 -useb | iex"
```

This installs `agentfit.exe` to `%LOCALAPPDATA%\Programs\AgentFit`, verifies
the SHA-256 checksum, and adds that directory to your **user** `PATH` (restart
the terminal). No administrator prompt.

## Manual download

1. Open the [Releases page](https://github.com/sassihamdi-CD/Agentfit/releases).
2. Download the archive for your platform:

   | Platform | Archive |
   | --- | --- |
   | Linux x86_64 | `agentfit-<ver>-x86_64-unknown-linux-gnu.tar.gz` |
   | Linux ARM64 | `agentfit-<ver>-aarch64-unknown-linux-gnu.tar.gz` |
   | Windows x86_64 | `agentfit-<ver>-x86_64-pc-windows-msvc.zip` |
   | macOS Apple Silicon | `agentfit-<ver>-aarch64-apple-darwin.tar.gz` |
   | macOS Intel | `agentfit-<ver>-x86_64-apple-darwin.tar.gz` |

3. Download `SHA256SUMS` and verify:

   ```bash
   sha256sum -c SHA256SUMS --ignore-missing   # Linux
   shasum -a 256 -c SHA256SUMS                # macOS
   ```

   ```powershell
   # Windows PowerShell: compare the hash of the zip with SHA256SUMS
   Get-FileHash .\agentfit-<ver>-x86_64-pc-windows-msvc.zip -Algorithm SHA256
   ```

4. Extract and place the binary somewhere on your `PATH`.

## From source

Requires Rust ≥ 1.85 (edition 2024):

```bash
git clone https://github.com/sassihamdi-CD/Agentfit.git
cd agentfit
cargo install --path crates/agentfit --locked
# or, without installing:
cargo build --release
./target/release/agentfit --version
```

## Verify the install

```bash
agentfit --version
agentfit --help
```

On a real terminal, running `agentfit` with no arguments opens the interactive
app and starts a read-only check automatically. In a pipe or CI, bare
`agentfit` prints help and exits `0`; use `agentfit doctor` for scripts.

## Update

Re-run the installer (it overwrites the binary in the install directory), or
download the newer archive manually. Configuration and backups are never
removed by updating the binary.

## Uninstall

- Remove the binary: `rm ~/.local/bin/agentfit` (or delete
  `%LOCALAPPDATA%\Programs\AgentFit` on Windows and remove it from user
  `PATH`).
- AgentFit stores no data of its own. Repair backups are files named
  `opencode.json*.bak-agentfit-*` next to your OpenCode config; remove them
  once you are happy with the repaired configuration.

## What the binary accesses

- Reads OpenCode configuration files discovered on your machine.
- Contacts Ollama only at the configured local address (default
  `http://127.0.0.1:11434`).
- Runs `<opencode> --version` to detect the installed CLI version.
- Writes only when you explicitly approve a repair (timestamped backups are
  created first) or confirm a Markdown export path.

See [`SECURITY.md`](SECURITY.md) for the full threat model.
