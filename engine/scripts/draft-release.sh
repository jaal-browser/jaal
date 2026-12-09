#!/usr/bin/env bash
# Drafts the GitHub release for $VERSION from a Windows workflow's update feed
# in updates/, fallback ZIP in zip/ and engine files in release-engine/, with
# docs/releases/$VERSION.md as the notes. Needs GH_TOKEN, VERSION, APP, GITHUB_REPOSITORY and GITHUB_SHA.
set -euo pipefail

channel=stable
release_flags=()
if [[ "$VERSION" == *-* ]]; then
  channel=alpha
  release_flags+=(--prerelease)
fi

if gh release view "$VERSION" --repo "$GITHUB_REPOSITORY" >/dev/null 2>&1; then
  echo "A release already exists for $VERSION. Review it and the artifacts from this run."
  exit 1
fi

notes="docs/releases/$VERSION.md"
if [[ -f "$notes" ]]; then
  release_flags+=(--notes-file "$notes")
else
  release_flags+=(--generate-notes)
fi

# Velopack lists the newly built files here. Earlier packages kept
# in updates/ for delta generation belong to their own releases.
manifest="assets.$channel.json"
filenames=$(jq -er '.[].RelativeFileName' "updates/$manifest")
assets=("updates/$manifest" "zip/$APP.zip" "zip/$APP.zip.sha256")
while IFS= read -r filename; do
  assets+=("updates/$filename")
done <<< "$filenames"

# The engine archive, manifest and symbols the release shipped, if the
# workflow downloaded them to release-engine/, so a UI-only release can reuse them.
if [[ -d release-engine ]]; then
  while IFS= read -r file; do
    assets+=("$file")
  done < <(find release-engine -type f | sort)
fi

index="releases.$channel.json"
# GithubSource merges the feeds from individual published releases.
jq -e --arg version "$VERSION" \
  '{Assets: [.Assets[] | select(.Version == $version)]} | select(any(.Assets[]; .Type == "Full"))' \
  "updates/$index" > "$index"
assets+=("$index")

gh release create "$VERSION" "${assets[@]}" --repo "$GITHUB_REPOSITORY" \
  --draft --title "$VERSION" --target "$GITHUB_SHA" "${release_flags[@]}"
