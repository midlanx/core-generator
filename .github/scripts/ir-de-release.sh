#!/bin/bash
# El IR (UAPI.merged.json) y los headers de la UAPI en C (UAPI.headers.tar.zst) de una GitHub Release de este repo,
# verificados contra el SHA256SUMS de esa Release.
#
#   ir-de-release.sh --hash HASH DESTINO   busca, entre las 30 Releases más nuevas, una con un UAPI.inputs cuyo sha256
#                                          es HASH (el hash de las entradas del IR: ir.yml). Si la hay, deja
#                                          su UAPI.merged.json, su UAPI.inputs y su UAPI.headers.tar.zst en DESTINO y sale
#                                          con 0; si no, sale con 3 sin tocar DESTINO. El sha256 de cada asset lo da la API de GitHub
#                                          (`digest`): para buscar no baja nada.
#   ir-de-release.sh --tag vX.Y.Z DESTINO  el IR de esa Release (y su UAPI.inputs y su UAPI.headers.tar.zst, si los
#                                          tiene: las Releases anteriores a v0.1.0-rc.1 no tienen el tarball y sólo
#                                          avisa) en DESTINO. Lo usa el CD cuando la Release de VERSION ya existe:
#                                          su IR ya está publicado y el crate de esa versión sale de ése.
#
# Cada archivo bajado se verifica contra su línea del SHA256SUMS de la Release. Se prueba sin red, con un `curl` de
# mentira que sirve una Release armada a mano: .github/scripts/test-ir-de-release.sh (meson test 'ir-de-release').
#
# Variables: GITHUB_REPOSITORY (por omisión midlanx/core-generator) y GH_TOKEN (opcional: sin token, la API permite
# 60 pedidos por hora). Pide curl, jq y sha256sum.
set -euo pipefail
[[ $# -eq 3 && ( "$1" == --hash || "$1" == --tag ) ]] || { echo "uso: $0 --hash HASH DESTINO | --tag vX.Y.Z DESTINO" >&2; exit 2; }
modo=$1 valor=$2 destino=$3
repo=${GITHUB_REPOSITORY:-midlanx/core-generator}

api() {
  local auth=()
  [[ -z "${GH_TOKEN:-}" ]] || auth=(-H "Authorization: Bearer $GH_TOKEN")
  curl -fsSL --retry 3 "${auth[@]}" -H "Accept: application/vnd.github+json" "https://api.github.com/repos/$repo/$1"
}

if [[ "$modo" == --hash ]]; then
  [[ "$valor" =~ ^[0-9a-f]{64}$ ]] || { echo "::error::'$valor' no es un sha256" >&2; exit 2; }
  tag=$(api "releases?per_page=30" | jq -r --arg d "sha256:$valor" \
    'first(.[] | select(.draft | not) | select(any(.assets[]; .name == "UAPI.inputs" and .digest == $d)) | .tag_name) // empty')
  if [[ -z "$tag" ]]; then
    echo "ninguna Release tiene un IR con las entradas $valor"
    exit 3
  fi
  echo "la Release $tag tiene el IR de estas entradas ($valor)"
else
  tag=$valor
fi

rel=$(api "releases/tags/$tag")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for a in UAPI.merged.json SHA256SUMS UAPI.inputs UAPI.headers.tar.zst; do
  url=$(jq -r --arg n "$a" '.assets[] | select(.name == $n) | .browser_download_url' <<<"$rel")
  if [[ -z "$url" ]]; then
    if [[ "$a" == UAPI.inputs ]]; then continue; fi
    if [[ "$a" == UAPI.headers.tar.zst && "$modo" == --tag ]]; then
      echo "::warning::la Release $tag no tiene UAPI.headers.tar.zst: es anterior a los headers de la UAPI en C (v0.1.0-rc.1)" >&2
      continue
    fi
    echo "::error::la Release $tag no tiene $a" >&2
    exit 1
  fi
  curl -fsSL --retry 3 -o "$tmp/$a" "$url"
done
# Cada archivo bajado, contra su línea del SHA256SUMS de la Release (UAPI.inputs y los headers no estaban en las
# Releases viejas).
(cd "$tmp" && grep -E '  (UAPI\.merged\.json|UAPI\.inputs|UAPI\.headers\.tar\.zst)$' SHA256SUMS | sha256sum -c --ignore-missing)
if [[ -f "$tmp/UAPI.headers.tar.zst" ]]; then
  grep -q '  UAPI\.headers\.tar\.zst$' "$tmp/SHA256SUMS" || { echo "::error::el SHA256SUMS de $tag no tiene los headers" >&2; exit 1; }
fi
grep -q '  UAPI\.merged\.json$' "$tmp/SHA256SUMS" || { echo "::error::el SHA256SUMS de $tag no tiene el IR" >&2; exit 1; }
if [[ "$modo" == --hash ]]; then
  [[ -f "$tmp/UAPI.inputs" && "$(sha256sum <"$tmp/UAPI.inputs" | cut -d' ' -f1)" == "$valor" ]] ||
    { echo "::error::el UAPI.inputs de $tag no es el de $valor" >&2; exit 1; }
fi
mkdir -p "$destino"
cp "$tmp/UAPI.merged.json" "$destino/"
[[ ! -f "$tmp/UAPI.inputs" ]] || cp "$tmp/UAPI.inputs" "$destino/"
[[ ! -f "$tmp/UAPI.headers.tar.zst" ]] || cp "$tmp/UAPI.headers.tar.zst" "$destino/"
echo "IR de la Release $tag: sha256 $(sha256sum <"$destino/UAPI.merged.json" | cut -d' ' -f1)"
