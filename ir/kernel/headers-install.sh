#!/bin/bash
# Instala los headers de la UAPI de C con kbuild (`make headers_install`) en DESTINO, de cero: el target kernel-headers
# de kernel/meson.build. headers_install copia con rsync sin --delete, así que un header que el kernel nuevo ya no
# tiene quedaría de un kernel anterior en un DESTINO que ya existía (y entraría al tarball y al oráculo). Por eso se
# borra DESTINO antes de instalar.
#
# uso: headers-install.sh KERNEL BUILD DESTINO
set -euo pipefail
[[ $# -eq 3 ]] || { echo "uso: $0 KERNEL BUILD DESTINO" >&2; exit 2; }
kernel=$1 build=$2 destino=$3
[[ -f "$kernel/Makefile" ]] || { echo "FALLA: $kernel no es un kernel (sin Makefile)" >&2; exit 1; }
[[ -n "$destino" && "$destino" != / ]] || { echo "FALLA: destino inválido '$destino'" >&2; exit 1; }
rm -rf -- "$destino"
make -s -C "$kernel" "O=$build" LLVM=1 "INSTALL_HDR_PATH=$destino" headers_install
[[ -d "$destino/include/linux" ]] || { echo "FALLA: headers_install no dejó $destino/include/linux" >&2; exit 1; }
