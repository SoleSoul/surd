#!/bin/sh
# Releases the version that's in Cargo.toml, on GitHub and the AUR:
#
#   ./release.sh ~/path/to/the/AUR/clone
#
# Nothing is published unless all the checks pass. If it stops in the middle,
# run it again.

set -eu
aur=$(cd "${1:?the folder of the AUR clone is missing}" && pwd)
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
tag=v$version
fail() { echo "release.sh: $*" >&2; exit 1; }

[ "$(git branch --show-current)" = main ] || fail "this isn't the main branch"
[ -z "$(git status --porcelain)" ] || fail "there are uncommitted changes"
grep -qF "## [$version]" CHANGELOG.md || fail "CHANGELOG.md doesn't have $version"

make check

if ! git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    git tag -a "$tag" -m "Surd $version"
fi
[ "$(git rev-parse "$tag^{commit}")" = "$(git rev-parse HEAD)" ] ||
    fail "$tag is another commit; a new version needs a new number"
git push origin main "$tag"

cd "$aur"
git pull -q --ff-only
sed -i "s/^pkgver=.*/pkgver=$version/; s/^pkgrel=.*/pkgrel=1/" PKGBUILD
# GitHub needs a moment until it has the archive
for _ in 1 2 3 4 5 6; do
    sleep 5
    updpkgsums && break
done
makepkg -f
makepkg --printsrcinfo > .SRCINFO
[ "$(pkg/surd/usr/bin/surd --version)" = "surd $version" ] || fail "the package is another version"
git diff --quiet || git commit -qam "Update to $version"
git push
git clean -fdXq
echo "Surd $version is on GitHub and the AUR"
