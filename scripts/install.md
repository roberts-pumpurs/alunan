# Install Alunan on Apple silicon

Use a native arm64 shell on macOS 27 or later. The installer checks for
Clang, the linker and the macOS SDK. If you need Apple's Command Line
Tools, run `xcode-select --install` and finish the installation first.

Install the latest [GitHub release](https://github.com/roberts-pumpurs/alunan/releases).

```sh
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh | sh
```

The installer writes to your home directory without sudo. If your shell
can't find `alunan`, run the export below and add it to `~/.zshrc` for
future sessions.

```sh
export PATH="$HOME/.local/bin:$PATH"
alunan targets
```

To run the [packaged examples](installed.md), open the active release
directory in a subshell.

```sh
(
  cd "$(dirname "$(readlink "$HOME/.local/bin/alunan")")/.." || exit 1
  bin/alunan check examples/grep.alu
  printf 'bark\noak\n' | bin/alunan run examples/grep.alu ark
)
```

The last command prints `bark`.

## Upgrade or roll back

Repeat the install command to upgrade. To install a specific version or
return to an earlier one, pass its release tag.

```sh
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh | sh -s -- v0.1.0
```

The installer also accepts `ALUNAN_VERSION` when you omit the argument.
It downloads `alunan-arm64-macos.tar.gz` and its `.sha256` file from the
same release. It verifies the SHA-256 checksum before extraction. This
checks the download for corruption. You still need to trust the release
publisher.

Each release lives under `~/.local/share/alunan/releases/<sha256>/`.
The installer checks `bin/alunan` and its tools in `libexec/alunan/`,
then atomically replaces the `~/.local/bin/alunan` symlink. A failed
upgrade leaves the previous command in place. The installer keeps older
releases and refuses to overwrite an unrelated command.

## Install from a local archive

With both release files in `target/`, run this command from the source
checkout. It uses the local files without contacting GitHub. The same
command works for offline rollback with a saved pair of release files.

```sh
ALUNAN_DIST_DIR="$PWD/target" sh scripts/install.sh
```

## Uninstall

These commands remove the command and all installed releases. Save any
changes you made to the packaged examples first.

```sh
rm "$HOME/.local/bin/alunan"
rm -rf "$HOME/.local/share/alunan/releases"
```
