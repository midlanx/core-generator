#!/bin/bash
# Prueba .github/scripts/ir-de-release.sh sin red y sin una Release real: un `curl` de mentira (primero en el PATH)
# sirve dos Releases armadas a mano (v0.2.0, con el IR, UAPI.inputs y los headers; v0.1.0, vieja: sin UAPI.inputs ni
# headers) con el formato de la API de GitHub que lee el script (assets con `digest` y `browser_download_url`).
# Cubre --hash (la encuentra, no la encuentra, el UAPI.inputs no coincide) y --tag (con y sin headers, y con un archivo
# que no coincide con el SHA256SUMS: tiene que fallar).
#
# uso: test-ir-de-release.sh RUTA_DE_ir-de-release.sh
set -euo pipefail
[[ $# -eq 1 && -f "$1" ]] || { echo "uso: $0 RUTA_DE_ir-de-release.sh" >&2; exit 2; }
script=$(realpath "$1")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fake=$tmp/fake
mkdir -p "$fake/bin" "$fake/files/v0.2.0" "$fake/files/v0.1.0"

sha() { sha256sum <"$1" | cut -d' ' -f1; }
falla() { echo "FALLA: $*" >&2; exit 1; }

printf '{"schema":"midland-uapi/1"}\n' >"$fake/files/v0.2.0/UAPI.merged.json"
printf 'llvm 23\nzstd v1.5.7\nkernel abc\n' >"$fake/files/v0.2.0/UAPI.inputs"
printf 'headers de mentira\n' >"$fake/files/v0.2.0/UAPI.headers.tar.zst"
(cd "$fake/files/v0.2.0" && sha256sum UAPI.merged.json UAPI.inputs UAPI.headers.tar.zst >SHA256SUMS)
printf '{"schema":"midland-uapi/1","viejo":true}\n' >"$fake/files/v0.1.0/UAPI.merged.json"
(cd "$fake/files/v0.1.0" && sha256sum UAPI.merged.json >SHA256SUMS)
hash_inputs=$(sha "$fake/files/v0.2.0/UAPI.inputs")

release() { # TAG: el JSON de una Release con los assets de su carpeta
  local tag=$1 f
  for f in "$fake/files/$tag"/*; do
    jq -n --arg n "$(basename "$f")" --arg d "sha256:$(sha "$f")" --arg u "https://release.invalid/$tag/$(basename "$f")" \
      '{name: $n, digest: $d, browser_download_url: $u}'
  done | jq -s --arg t "$tag" '{tag_name: $t, draft: false, assets: .}'
}
release v0.2.0 >"$fake/tag-v0.2.0.json"
release v0.1.0 >"$fake/tag-v0.1.0.json"
jq -s '.' "$fake/tag-v0.2.0.json" "$fake/tag-v0.1.0.json" >"$fake/releases.json"

cat >"$fake/bin/curl" <<'CURL'
#!/bin/bash
# curl de mentira: la API y las descargas salen de $FAKE; cualquier otra URL es un error.
set -euo pipefail
salida="" url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) salida=$2; shift 2 ;;
    -H|--retry) shift 2 ;;
    -*) shift ;;
    *) url=$1; shift ;;
  esac
done
case "$url" in
  https://api.github.com/repos/*/releases\?per_page=30) src=$FAKE/releases.json ;;
  https://api.github.com/repos/*/releases/tags/*) src=$FAKE/tag-${url##*/}.json ;;
  https://release.invalid/*) src=$FAKE/files/${url#https://release.invalid/} ;;
  *) echo "curl de mentira: URL inesperada $url" >&2; exit 22 ;;
esac
[[ -f "$src" ]] || { echo "curl de mentira: no hay $src" >&2; exit 22; }
if [[ -n "$salida" ]]; then cp "$src" "$salida"; else cat "$src"; fi
CURL
chmod +x "$fake/bin/curl"
export FAKE=$fake PATH="$fake/bin:$PATH"
export GITHUB_REPOSITORY=midlanx/core-generator
unset GH_TOKEN

# --hash: la Release que tiene ese UAPI.inputs
"$script" --hash "$hash_inputs" "$tmp/d1" >"$tmp/salida" 2>&1 || { cat "$tmp/salida" >&2; falla "--hash con la Release v0.2.0 salió con error"; }
grep -q 'la Release v0.2.0 tiene el IR' "$tmp/salida" || falla "--hash no dijo que es la v0.2.0"
for a in UAPI.merged.json UAPI.inputs UAPI.headers.tar.zst; do
  cmp "$fake/files/v0.2.0/$a" "$tmp/d1/$a" || falla "--hash no dejó $a igual al de la Release"
done

# --hash de algo que ninguna Release tiene: sale con 3 y no toca el destino
rc=0
"$script" --hash "$(printf 'otra cosa' | sha256sum | cut -d' ' -f1)" "$tmp/d2" >"$tmp/salida" 2>&1 || rc=$?
[[ $rc -eq 3 ]] || { cat "$tmp/salida" >&2; falla "--hash sin Release tendría que salir con 3 y salió con $rc"; }
[[ ! -e "$tmp/d2" ]] || falla "--hash sin Release tocó el destino"

# --hash que no es un sha256: error de uso (no 0 ni 3)
rc=0
"$script" --hash nada "$tmp/d3" >/dev/null 2>&1 || rc=$?
[[ $rc -eq 2 ]] || falla "--hash 'nada' tendría que salir con 2 y salió con $rc"

# --hash: la Release dice tener ese UAPI.inputs (su digest) pero lo bajado no coincide: error
cp "$fake/files/v0.2.0/UAPI.inputs" "$tmp/inputs.ok"
printf 'otro contenido\n' >"$fake/files/v0.2.0/UAPI.inputs"
rc=0
"$script" --hash "$hash_inputs" "$tmp/d4" >"$tmp/salida" 2>&1 || rc=$?
[[ $rc -ne 0 && $rc -ne 3 ]] || { cat "$tmp/salida" >&2; falla "--hash con un UAPI.inputs distinto del anunciado tendría que fallar (salió con $rc)"; }
cp "$tmp/inputs.ok" "$fake/files/v0.2.0/UAPI.inputs"

# --tag con todo: el IR, UAPI.inputs y los headers
"$script" --tag v0.2.0 "$tmp/d5" >"$tmp/salida" 2>&1 || { cat "$tmp/salida" >&2; falla "--tag v0.2.0 salió con error"; }
for a in UAPI.merged.json UAPI.inputs UAPI.headers.tar.zst; do
  cmp "$fake/files/v0.2.0/$a" "$tmp/d5/$a" || falla "--tag v0.2.0 no dejó $a igual"
done

# --tag de una Release vieja: sin headers ni inputs, avisa y deja sólo el IR
"$script" --tag v0.1.0 "$tmp/d6" >"$tmp/salida" 2>&1 || { cat "$tmp/salida" >&2; falla "--tag v0.1.0 salió con error"; }
grep -q 'no tiene UAPI.headers.tar.zst' "$tmp/salida" || falla "--tag v0.1.0 no avisó que le faltan los headers"
cmp "$fake/files/v0.1.0/UAPI.merged.json" "$tmp/d6/UAPI.merged.json" || falla "--tag v0.1.0 no dejó el IR"
[[ ! -e "$tmp/d6/UAPI.headers.tar.zst" && ! -e "$tmp/d6/UAPI.inputs" ]] || falla "--tag v0.1.0 dejó lo que la Release no tiene"

# --tag con un archivo que no coincide con el SHA256SUMS (los headers adulterados): tiene que fallar
printf 'adulterado\n' >"$fake/files/v0.2.0/UAPI.headers.tar.zst"
rc=0
"$script" --tag v0.2.0 "$tmp/d7" >"$tmp/salida" 2>&1 || rc=$?
[[ $rc -ne 0 ]] || falla "--tag con los headers adulterados tendría que fallar"
[[ ! -e "$tmp/d7/UAPI.headers.tar.zst" ]] || falla "--tag dejó unos headers que no coinciden con el SHA256SUMS"

echo "ir-de-release.sh: --hash (encontrada, ninguna, no es sha256, inputs distinto) y --tag (completa, vieja, adulterada) como se espera"
