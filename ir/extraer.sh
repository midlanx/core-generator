#!/bin/bash
# La extracción que se publica: el kernel fijado (ir/linux), todos los manifiestos y la disponibilidad (`desde`), con
# sus pruebas. La corren el CI (cuando cambian las entradas del IR) y el CD, y es la misma en local. Está acá, en ir/,
# y no en el workflow: así sus opciones son parte de las entradas del IR (el hash de ir/ en .github/workflows/ir.yml).
#
# Uso: ir/extraer.sh   (desde cualquier lado). Deja el IR en ir/build/UAPI.merged.json. El builddir es ir/build a
# propósito: el IR guarda la ruta de cada manifiesto relativa al builddir (`../manifest/base.manifest`).
#
# Pide el kernel (git submodule update --init --checkout --depth 1 ir/linux, o el sparse del CI), LLVM (CC=clang) y
# red (la disponibilidad lee la historia del kernel del espejo de GitHub).
set -euo pipefail
cd "$(dirname "$0")"
if [[ -d build ]]; then
  meson setup --reconfigure build -Dextraer=enabled -Ddisponibilidad=enabled -Dsmoke=false
else
  meson setup build -Dextraer=enabled -Ddisponibilidad=enabled
fi
meson compile -C build
meson test -C build --print-errorlogs
