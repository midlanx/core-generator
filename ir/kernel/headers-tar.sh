#!/bin/bash
# Los headers de la UAPI de C, instalados por kbuild (`make headers_install`, el target kernel-headers de
# kernel/meson.build), en un tarball reproducible: UAPI.headers.tar.zst, con `include/` adentro. Salen del mismo kernel
# fijado y del mismo commit que el IR, así que C (estos headers) y Rust (el IR) no pueden divergir (src/oracle lo verifica).
#
# Reproducible: orden por nombre, dueño 0, permisos normalizados, fecha de cada archivo = la del commit del kernel (no la
# del momento de armarlo), tar en formato gnu (sin atime/ctime) y zstd en un solo hilo. Dos construcciones dan el mismo
# sha256 (con la misma versión de zstd: el IR ya depende de la versión de LLVM, y esta de la de zstd).
#
# uso: headers-tar.sh DIR_DE_headers_install KERNEL SALIDA.tar.zst
set -euo pipefail
[[ $# -eq 3 ]] || { echo "uso: $0 DIR_DE_headers_install KERNEL SALIDA.tar.zst" >&2; exit 2; }
headers=$1 kernel=$2 salida=$3
[[ -d "$headers/include/linux" ]] || { echo "FALLA: $headers no tiene include/linux (¿headers_install?)" >&2; exit 1; }
fecha=$(git -C "$kernel" log -1 --format=%ct HEAD)
[[ "$fecha" =~ ^[0-9]+$ ]] || { echo "FALLA: no pude leer la fecha del commit de $kernel" >&2; exit 1; }
export LC_ALL=C
tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$fecha" --mode='u=rwX,g=rX,o=rX' \
  -C "$headers" -cf - include | zstd -q -19 -T1 --no-progress -f -o "$salida"
zstd -q -t "$salida"
