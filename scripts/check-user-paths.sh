#!/usr/bin/env bash
# できた実行ファイルに、個人のユーザーフォルダーのパス（C:\Users\名前、/home/名前）が
# 残っていないかを確かめる。GitHub のビルド用のユーザー（runneradmin、runner）は個人ではないので通す。
# 使い方: scripts/check-user-paths.sh [実行ファイル]
set -euo pipefail
bin=${1:-}
if [ -z "$bin" ]; then
  bin=target/release/sabinekoview
  if [ -f "$bin.exe" ]; then bin=$bin.exe; fi
fi
[ -f "$bin" ] || { echo "::error::$bin がない"; exit 1; }

# 文字の間の NUL を除いたものも調べる（Windows の UTF-16 の文字列のため）。
found=$( { cat "$bin"; tr -d '\000' <"$bin"; } |
  { LC_ALL=C grep -aoiE '[\\/](users|home)[\\/]+[a-z0-9._-]+' || true; } | sort | uniq -c)
echo "$bin のユーザーフォルダー:"
echo "${found:-（なし）}"
if [ -n "$found" ] && grep -qviE '[\\/](runneradmin|runner)$' <<<"$found"; then
  echo "::error::ビルド用のユーザー以外のフォルダー名が、実行ファイルに入っている"
  exit 1
fi
