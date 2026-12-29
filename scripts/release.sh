#!/usr/bin/env bash
# Local release: builds Rask-<version>.dmg, creates the annotated tag v<version>, pushes it and
# publishes a GitHub release with the .dmg (gh); then commits and pushes to main the README's
# download link pointing at that release.
# <version> comes from apps/rask/Cargo.toml.
# Refuses to run without RASK_SIGN_IDENTITY and RASK_NOTARY_PROFILE (ADR-0017): an unsigned
# release would break self-update for every user of a signed version (ADR-0013).
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "release: $*" >&2; exit 1; }

[[ -n "${RASK_SIGN_IDENTITY:-}" && -n "${RASK_NOTARY_PROFILE:-}" ]] ||
  die "defina RASK_SIGN_IDENTITY e RASK_NOTARY_PROFILE: toda release sai assinada e notarizada (ADR-0017)"

version=$(cd apps/rask && cargo pkgid | sed 's/.*[#@]//')
tag=v$version

[[ -z "$(git status --porcelain)" ]] || die "há mudanças não commitadas"
[[ "$(git branch --show-current)" == main ]] || die "a release sai da main"
git fetch --quiet --tags origin main
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || die "a main local difere de origin/main"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then die "a tag $tag já existe"; fi
gh auth status >/dev/null 2>&1 || die "gh não está autenticado (rode gh auth login)"

make dmg
# The tag must name exactly the source that was built (a version bump can rewrite Cargo.lock).
[[ -z "$(git status --porcelain)" ]] || die "a build alterou arquivos versionados; commite e rode de novo"

dmg=apps/rask/target/dist/Rask-$version.dmg

git tag -a "$tag" -m "Rask $version"
git push origin "$tag" || { git tag -d "$tag" >/dev/null; die "falha ao enviar a tag $tag"; }
gh release create "$tag" "$dmg" --verify-tag --title "Rask $version" --generate-notes ||
  die "tag $tag enviada, mas a release falhou; refaça com: gh release create $tag $dmg --verify-tag --title 'Rask $version' --generate-notes"

# Only now that the release exists, point the README's download link at it.
sed -E "s|\[Rask-[^]]*\.dmg\]\(\.\./\.\./releases/download/[^)]*\)|[Rask-$version.dmg](../../releases/download/$tag/Rask-$version.dmg)|" \
  README.md >README.md.tmp && mv README.md.tmp README.md
if git diff --quiet -- README.md; then
  echo "release: aviso: nenhum link de download encontrado no README.md" >&2
else
  git commit --quiet -m "docs(readme): aponta o download para a release $tag" -- README.md
  git push --quiet origin main || die "release publicada, mas o push do README falhou; rode: git push origin main"
fi
