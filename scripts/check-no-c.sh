#!/usr/bin/env bash
# 純Rustの確認：C/C++ をビルドする依存が無いことを確かめる。
#
# 1. cargo tree で cc クレート（と cmake・bindgen）が依存に入っていないかを見る。
#    例外：wayland-backend は cc を build-dependency に書いているが、C をビルドするのは
#    "log" 機能を有効にしたときだけ。SabiNekoView ではこの機能を使わないので、その場合に限り許す。
# 2. ビルドの後に、build スクリプトが C のオブジェクト（.o .a .obj .lib）を作っていないかを見る。
#
# 使い方: scripts/check-no-c.sh [ターゲット]   （ビルドの後に実行する）
set -euo pipefail

target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
echo "target: $target"
fail=0

# cc に直接依存しているクレートのうち、許していないもの
allowed_cc_users="wayland-backend"
for krate in cc cmake bindgen; do
  if ! out=$(cargo tree --target "$target" -e normal,build -i "$krate" --depth 1 --prefix none 2>/dev/null); then
    echo "ok: $krate は依存に無い"
    continue
  fi
  users=$(echo "$out" | tail -n +2 | { grep -v '^\[' || true; } | awk '{print $1}' | sort -u)
  if [ -z "$users" ]; then
    echo "ok: $krate は依存に無い"
    continue
  fi
  for u in $users; do
    if [ "$krate" = "cc" ] && [[ " $allowed_cc_users " == *" $u "* ]]; then
      echo "note: $u が cc を build-dependency に持つ（例外として扱う。下で機能を確かめる）"
    else
      echo "NG: $u が $krate に依存している"
      fail=1
    fi
  done
done

# wayland-backend の "log" 機能（C の shim をビルドする）が有効になっていないか
if cargo tree --target "$target" -e features -i wayland-backend >/tmp/wb-features.txt 2>/dev/null; then
  if grep -q 'wayland-backend feature "log"' /tmp/wb-features.txt; then
    echo "NG: wayland-backend の log 機能が有効（C をビルドする）"
    fail=1
  else
    echo "ok: wayland-backend の log 機能は無効"
  fi
fi

# build スクリプトの出力に C のオブジェクトが無いか
if [ -d target ]; then
  # Rust の proc-macro が Windows で作るインポートライブラリ（*.dll.lib / *.dll.a）は C ではないので除く。
  objs=$(find target -path '*/build/*/out/*' \( -name '*.o' -o -name '*.a' -o -name '*.obj' -o -name '*.lib' \) \
    ! -name '*.dll.lib' ! -name '*.dll.a' 2>/dev/null || true)
  if [ -n "$objs" ]; then
    echo "NG: build スクリプトが C のオブジェクトを作っている:"
    echo "$objs"
    fail=1
  else
    echo "ok: build スクリプトが作った C のオブジェクトは無い"
  fi
fi

exit $fail
