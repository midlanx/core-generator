#!/bin/bash
# Imprime los patrones del sparse checkout del kernel fijado (sintaxis de .gitignore, modo no-cone) para los manifiestos
# que se pasan. Los usa la extracción del CI y del CD (.github/actions/kernel-sparse): con todos los manifiestos baja
# ~15.400 archivos del kernel en lugar de ~94.900.
#
# Medido el 2026-12-02 con strace sobre la extracción completa (kbuild, src/extract y src/merge, en la imagen del CI):
# se abren 4.358 archivos del kernel (29 MB de 1,6 GB). Los patrones los cubren con margen por carpeta, para no depender
# de una lista exacta: con ellos el IR sale idéntico byte a byte al del kernel completo. Un manifiesto nuevo suma su
# carpeta sola; si un .c nuevo incluye algo de otra carpeta, kbuild falla ruidoso y se agrega acá.
#
# uso (desde la raíz del repo): ir/kernel/sparse-checkout.sh ir/manifest/base.manifest ir/manifest/features/*.manifest \
#   | git -C ir/linux sparse-checkout set --no-cone --stdin
set -euo pipefail
[[ $# -gt 0 ]] || { echo "uso: $0 MANIFIESTO..." >&2; exit 2; }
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
# Lo que `prepare` de kbuild compila siempre, pidan lo que pidan los manifiestos: bounds.h, timeconst.h y
# rq-offsets.h (que incluye los headers de kernel/sched/). Medido con el smoke (-Dsmoke=true): sin esto, prepare falla.
/kernel/bounds.c
/kernel/time/timeconst.bc
/kernel/sched/*
!/kernel/sched/*/
/kernel/*.h
P
echo "# Las carpetas de los .c que nombran los manifiestos (src y tu), sin sus subcarpetas, y los .h de la carpeta de"
echo "# arriba (los \`#include \"../x.h\"\`)."
cat "$@" | sed 's/#.*//' \
  | awk '$1 == "src" || $1 == "tu" { sub(/\/[^\/]+$/, "", $2); print $2 }' | sort -u \
  | while read -r d; do echo "/$d/*"; echo "!/$d/*/"; [[ "$d" == */* ]] && echo "/${d%/*}/*.h"; done
cat <<'P'
# Headers de subcarpetas que incluyen esos .c (medido).
/fs/tests/
/kernel/sched/ext/
/net/core/dev.h
/security/selinux/include/
P
