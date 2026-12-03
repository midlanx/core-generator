#!/bin/bash
# Imprime los patrones del sparse checkout del kernel fijado (sintaxis de .gitignore, modo no-cone) para el repo cuya
# raíz es $1. Los usa el smoke-extraer del CI (.github/actions/kernel-sparse): baja ~15.400 archivos del kernel en
# lugar de ~94.900.
#
# Medido el 2026-12-02 con strace sobre la extracción completa (kbuild, src/extract y src/merge, en la imagen del CI):
# se abren 4.358 archivos del kernel (29 MB de 1,6 GB). Los patrones los cubren con margen por carpeta, para no depender
# de una lista exacta: con ellos el IR sale idéntico byte a byte al del kernel completo. Un manifiesto nuevo suma su
# carpeta sola; si un .c nuevo incluye algo de otra carpeta, kbuild falla ruidoso y se agrega acá.
#
# uso: kernel/sparse-checkout.sh RAIZ_DEL_REPO | git -C linux sparse-checkout set --no-cone --stdin
set -euo pipefail
raiz=$1
cat <<'P'
# kbuild: allyesconfig lee los Kconfig de todo el árbol; los Makefile y Kbuild arman los .o pedidos.
Kconfig*
Makefile*
Kbuild*
# Los headers, la arquitectura y las herramientas de kbuild (objtool y lo que compila).
/include/
/arch/x86/
/scripts/
/tools/objtool/
/tools/lib/
/tools/include/
/tools/arch/x86/
/tools/build/
/tools/scripts/
P
echo "# Las carpetas de los .c que nombran los manifiestos (src y tu), sin sus subcarpetas, y los .h de la carpeta de"
echo "# arriba (los \`#include \"../x.h\"\`)."
cat "$raiz"/manifest/base.manifest "$raiz"/manifest/features/*.manifest | sed 's/#.*//' \
  | awk '$1 == "src" || $1 == "tu" { sub(/\/[^\/]+$/, "", $2); print $2 }' | sort -u \
  | while read -r d; do echo "/$d/*"; echo "!/$d/*/"; [[ "$d" == */* ]] && echo "/${d%/*}/*.h"; done
cat <<'P'
# Headers de subcarpetas que incluyen esos .c (medido).
/fs/tests/
/kernel/sched/ext/
/net/core/dev.h
/security/selinux/include/
P
