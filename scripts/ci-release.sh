#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

if ! tag=$(git describe --tags --exact-match --match 'v[0-9]*' 2>/dev/null) ||
    ! printf '%s\n' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo 'Check out a release tag such as v0.1.0.' >&2
    exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
    echo 'Build the release from a clean checkout.' >&2
    exit 1
fi

nix develop --no-update-lock-file .#release -c scripts/build-macos.sh

# Exercise the packaged tools without the Nix shell or an existing installation.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work" PATH=/usr/bin:/bin
ALUNAN_DIST_DIR="$PWD/target" sh scripts/install.sh
alunan="$HOME/.local/bin/alunan"
"$alunan" check examples/grep.alu
"$alunan" build examples/grep.alu -o "$work/default"
"$alunan" build --backend mlir examples/grep.alu -o "$work/mlir"
for backend in c llvm; do
    if "$alunan" build --backend "$backend" examples/grep.alu -o "$work/other" 2>"$work/error"; then
        echo "unexpected release backend $backend" >&2
        exit 1
    fi
    grep -q 'only builds with MLIR' "$work/error"
done
printf 'bark\n' > "$work/expected"
for command in "$work/default" "$work/mlir"; do
    printf 'bark\noak\n' | "$command" ark > "$work/output"
    cmp "$work/expected" "$work/output"
done

archive=target/alunan-arm64-macos.tar.gz
read -r digest _ < "$archive.sha256"
cat <<END
The installed compiler passed. To stage the release and verify the upload, run

git push origin refs/tags/$tag
gh release create $tag --draft --verify-tag --generate-notes $archive $archive.sha256
gh workflow run release.yml --ref $tag -f sha256=$digest

After the workflow passes, review the draft and publish it manually.
END
