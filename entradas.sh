#!/bin/bash
# Las entradas de cada paso del pipeline, por su contenido: imprime una línea por entrada, ordenadas. El sha256 de esa
# lista es el hash del paso: si no cambió, el paso no se repite (se reutiliza lo que ya salió con ese hash).
#
#   ./entradas.sh ir [LLVM]   las entradas del IR: la versión de LLVM con que se extrae, el commit del kernel fijado,
#                             todo ir/ (manifiestos, kernel.config, el código del generador y su build), lo que del
#                             workspace de Cargo compila src/merge y src/since, y el toolchain de Rust. LLVM: en el CI,
#                             la versión del paquete libclang1-23 de apt.llvm.org (la que se instala); por omisión, la
#                             primera línea de `clang --version` (en local: otra versión, otro hash).
#   ./entradas.sh uapi IR     las entradas del crate: el sha256 del IR y todo uapi/ (el generador de la UAPI, el
#                             crate escrito a mano y sus pruebas), con lo que del workspace compila el generador.
#
# Uso: ./entradas.sh ir "$LLVM" > UAPI.inputs && sha256sum UAPI.inputs
#
# Una línea por entrada: `llvm <versión>`, `kernel <commit>`, `ir <sha256>`, `file <sha256> <ruta>` (el contenido del
# árbol de trabajo, no el de HEAD: un cambio sin commitear también cambia el hash) y `crate <nombre> <versión>
# <checksum>` (del Cargo.lock, sólo los paquetes que usa ese paso: subir una dependencia del generador de la UAPI no
# cambia el hash del IR). Los .md y docs/ no cuentan: no cambian lo que sale.
set -euo pipefail
# La ruta del IR, relativa a donde se llamó; después todo corre desde la raíz del repo.
if [[ "${1:-}" == uapi && -f "${2:-}" ]]; then set -- uapi "$(realpath "$2")"; fi
cd "$(dirname "$0")"

# `file <sha256> <ruta>` de los archivos de git (los versionados y los nuevos sin ignorar) bajo las rutas pedidas.
files() {
  git ls-files -co --exclude-standard -z -- "$@" ':!:*.md' ':!:**/docs/**' | LC_ALL=C sort -z -u |
    while IFS= read -r -d '' f; do
      # Un archivo borrado sin commitear, o un submódulo (ir/linux va aparte, por su commit).
      [[ -f "$f" ]] || continue
      printf 'file %s %s\n' "$(sha256sum <"$f" | cut -d' ' -f1)" "$f"
    done
}

# `crate <nombre> <versión> <checksum>` de los paquetes del Cargo.lock de la raíz que usan los paquetes pedidos (su
# clausura de dependencias). Los paquetes del repo no tienen checksum ("local"): su código ya está en `file`.
lock() {
  awk -v roots="$*" '
    function flush() {
      if (name == "") return
      key = name " " ver
      sum[key] = (cks == "" ? "local" : cks)
      deps[key] = dl
      first[name] = key
      name = ""; ver = ""; cks = ""; dl = ""
    }
    /^\[\[package\]\]/ { flush(); next }
    /^name = /         { name = $3; gsub(/"/, "", name); next }
    /^version = /      { ver = $3; gsub(/"/, "", ver); next }
    /^checksum = /     { cks = $3; gsub(/"/, "", cks); next }
    /^dependencies = \[/ { indeps = 1; next }
    indeps && /^\]/    { indeps = 0; next }
    indeps             { d = $0; gsub(/^ *"|",? *$/, "", d); dl = dl "\n" d; next }
    END {
      flush()
      n = split(roots, r, " ")
      for (i = 1; i <= n; i++) {
        if (!(r[i] in first)) { print "entradas.sh: " r[i] " no está en Cargo.lock" > "/dev/stderr"; exit 1 }
        q[++qn] = first[r[i]]
      }
      while (qi < qn) {
        k = q[++qi]
        if (k in seen) continue
        seen[k] = 1
        m = split(deps[k], dd, "\n")
        for (j = 1; j <= m; j++) {
          if (dd[j] == "") continue
          split(dd[j], p, " ")
          # "nombre" si hay una sola versión en el lock; "nombre versión (fuente)" si hay varias.
          q[++qn] = (p[2] != "") ? p[1] " " p[2] : first[p[1]]
        }
      }
      for (k in seen) print "crate " k " " sum[k]
    }' Cargo.lock | LC_ALL=C sort
}

case "${1:-}" in
  ir)
    llvm=${2:-$(clang --version | head -1)}
    kernel=$(git ls-files -s ir/linux | awk '$1 == "160000" { print $2 }')
    [[ "$kernel" =~ ^[0-9a-f]{40}$ ]] || { echo "entradas.sh: no encuentro el commit fijado de ir/linux" >&2; exit 1; }
    echo "llvm $llvm"
    echo "kernel $kernel"
    files ir Cargo.toml rust-toolchain.toml entradas.sh ':!:ir/linux'
    lock midland-ir-merge midland-ir-since
    ;;
  uapi)
    [[ -f "${2:-}" ]] || { echo "uso: $0 uapi UAPI.merged.json" >&2; exit 2; }
    echo "ir $(sha256sum <"$2" | cut -d' ' -f1)"
    files uapi Cargo.toml rust-toolchain.toml entradas.sh
    lock midland-uapi-rust
    ;;
  *)
    echo "uso: $0 ir [LLVM] | $0 uapi UAPI.merged.json" >&2
    exit 2
    ;;
esac
