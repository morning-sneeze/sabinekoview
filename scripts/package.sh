#!/usr/bin/env bash
# 配布するファイルを dist/ に作る（cargo build --release の後に実行する）。
#   Windows: sabinekoview-<版>-windows-x86_64.zip
#   Linux:   sabinekoview-<版>-linux-x86_64.tar.gz（zip では実行権限が落ちるため）
# 入れるのは、実行ファイル、LICENSE、THIRD-PARTY-LICENSES.md の3つだけ。
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
docs=(LICENSE THIRD-PARTY-LICENSES.md)
rm -rf dist
mkdir dist

exe=target/release/sabinekoview.exe
if [ -f "$exe" ]; then
  # Visual C++ 再頒布可能パッケージの DLL を使っていると、入っていない PC で起動できない。
  if dll=$(LC_ALL=C grep -aoiE '(vcruntime|msvcp)[0-9_]+\.dll' "$exe" | sort -u) && [ -n "$dll" ]; then
    echo "::error::Windows に入っていないことがある DLL を使っている: $dll"
    exit 1
  fi
  scripts/check-user-paths.sh "$exe"
  out=dist/sabinekoview-$version-windows-x86_64.zip
  # エクスプローラーの「すべて展開」は zip の名前のフォルダーを作るので、中にフォルダーは作らない。
  7z a -tzip -mx=9 "$out" "./$exe" "${docs[@]/#/./}" >/dev/null
  list=$(7z l -ba -slt "$out" | tr -d '\r' | sed -n 's/^Path = //p')
  want=$(printf '%s\n' "${exe##*/}" "${docs[@]}")
else
  exe=target/release/sabinekoview
  scripts/check-user-paths.sh "$exe"
  out=dist/sabinekoview-$version-linux-x86_64.tar.gz
  # 端末で展開しても散らばらないように、フォルダーに入れる。作った人のユーザー名は入れない。
  stage=$(mktemp -d)
  trap 'rm -rf "$stage"' EXIT
  mkdir "$stage/sabinekoview"
  install -m 755 "$exe" "$stage/sabinekoview/"
  install -m 644 "${docs[@]}" "$stage/sabinekoview/"
  tar --owner=0 --group=0 --numeric-owner --sort=name -czf "$out" -C "$stage" sabinekoview
  list=$(tar -tzf "$out" | grep -v '/$')
  want=$(printf 'sabinekoview/%s\n' "${exe##*/}" "${docs[@]}")
fi

echo "$out の中身:"
echo "$list"
if [ "$(sort <<<"$list")" != "$(sort <<<"$want")" ]; then
  echo "::error::入れるはずの3つのファイルと違う"
  exit 1
fi
(cd dist && sha256sum -- *)
