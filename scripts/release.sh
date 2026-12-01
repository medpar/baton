#!/usr/bin/env bash
# Bump the version everywhere, commit, tag and push. CI builds and publishes.
# Usage: scripts/release.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."
v="${1:?usage: scripts/release.sh <version>}"
[[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version must look like 1.2.3"; exit 1; }
git diff --quiet && git diff --cached --quiet || { echo "commit your changes first"; exit 1; }
# First `version = "..."` in each manifest is the package/workspace version.
perl -0pi -e "s/^version = \"[^\"]+\"/version = \"$v\"/m" Cargo.toml src-tauri/Cargo.toml
perl -pi -e "s/\"version\": \"\d+\.\d+\.\d+\"/\"version\": \"$v\"/" src-tauri/tauri.conf.json package.json
cargo update -w --offline >/dev/null 2>&1 || cargo update -w >/dev/null
git add Cargo.toml Cargo.lock src-tauri/Cargo.toml src-tauri/tauri.conf.json package.json
git commit -m "Release v$v"
git tag "v$v"
git push origin HEAD "v$v"
echo "Tagged v$v. Follow the build: gh run watch \$(gh run list -w Release -L1 --json databaseId -q '.[0].databaseId')"
