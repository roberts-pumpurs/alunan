# Release the macOS preview

## Prepare the repository

Review the history and the files you intend to publish, including
[benchmark submissions](../scripts/ergonomics/results/baseline/) and
third-party notices. Confirm the repository visibility with its owner.
The public installer needs anonymous access to both Pages and release assets.

Push the reviewed commit to main and wait for [CI](../.github/workflows/ci.yml).
In Settings → Pages, choose GitHub Actions as the publishing source.
Run [Pages](../.github/workflows/pages.yml) on main if the site has yet to deploy.
Verify the published script against the checkout.

```sh
mkdir -p target
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh -o target/install.sh
cmp scripts/install.sh target/install.sh
```

## Build and stage

Use an Apple silicon Mac with [these tool versions](macos-toolchain.txt)
and the [Rust and Nix prerequisites](../CONTRIBUTING.md#build-and-test).
Use a clean checkout at the reviewed commit. Pick a fresh version for each
release. For the first preview, run the following commands at the repository root.

```sh
git tag -a v0.1.0 -m 'Alunan 0.1.0'
scripts/ci-release.sh
```

The script builds the archive locally, installs it in a temporary home
and compares grep output from the default and explicit MLIR builds.
It prints the commands to push the tag, upload a draft with both assets
and start [draft verification](../.github/workflows/release.yml).
Review those commands before running them. The workflow compares the
uploaded bytes with the SHA-256 from the release Mac.

## Publish and check

Review the draft and publish it as the latest release once verification
passes. Test the [installation instructions](install.md) on a separate
Mac. Build and run the [first example](../README.md#try-alunan).
The checksum detects a damaged download. The archive has no Developer ID
signature or notarization. For a rollback, select the previous release as
latest and give users the [versioned install command](install.md#upgrade-or-roll-back).
