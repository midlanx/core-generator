#!/bin/bash
# La prueba del tarball de los headers de la UAPI (meson test 'tarball de headers'):
#  1. lo que lista `tar -t` es exactamente el árbol instalado (`include/` y todo lo que tiene adentro): ni un header
#     de más (uno viejo de otro kernel) ni de menos;
#  2. rearmarlo en un directorio temporal, con el mismo headers-tar.sh y los mismos headers instalados, da los mismos
#     bytes que el que se publica (sha256): es reproducible.
#
# uso: test-headers-tar.sh DIR_DE_headers_install KERNEL TARBALL
set -euo pipefail
[[ $# -eq 3 ]] || { echo "uso: $0 DIR_DE_headers_install KERNEL TARBALL" >&2; exit 2; }
headers=$1 kernel=$2 tarball=$3
aqui=$(cd "$(dirname "$0")" && pwd)
export LC_ALL=C
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

zstd -q -d -c "$tarball" | tar -t | sed 's|/$||' | sort >"$tmp/en-el-tarball"
(cd "$headers" && find include | sort) >"$tmp/instalado"
if ! diff -u "$tmp/instalado" "$tmp/en-el-tarball" >"$tmp/dif"; then
  echo "FALLA: el tarball y el árbol instalado no listan lo mismo (- instalado, + tarball):" >&2
  cat "$tmp/dif" >&2
  exit 1
fi
bash "$aqui/headers-tar.sh" "$headers" "$kernel" "$tmp/otra.tar.zst"
a=$(sha256sum <"$tarball" | cut -d' ' -f1)
b=$(sha256sum <"$tmp/otra.tar.zst" | cut -d' ' -f1)
[[ "$a" == "$b" ]] || { echo "FALLA: rearmado el tarball da otro sha256 ($b y no $a): no es reproducible" >&2; exit 1; }

[[ -s "$tmp/instalado" ]] || { echo "FALLA: no hay nada instalado en $headers/include" >&2; exit 1; }
echo "tarball de headers: sha256 $a reproducido, $(wc -l <"$tmp/instalado") entradas iguales a las del árbol instalado"
