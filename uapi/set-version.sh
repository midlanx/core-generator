#!/bin/bash
# Pone la versión de VERSION (la raíz del repo) en uapi/midland-uapi/Cargo.toml, que en el repo está siempre en 0.0.0.
# La versión tiene una sola fuente, VERSION, para los dos generadores (William: una sola versión). Lo corren el CD,
# antes de empaquetar, y el CI, para el `cargo publish --dry-run`: siempre después de las pruebas (tests/hello y
# tests/disponible corren con --locked contra sus Cargo.lock, que registran el crate en 0.0.0).
#
# Además rehace con cargo el Cargo.lock del crate (registra su versión; el crate no tiene dependencias) y verifica con
# `cargo metadata` que el paquete quedó con la versión de VERSION. Deja el árbol modificado: en el CI y el CD es un
# checkout descartable; en local, `git checkout uapi/midland-uapi/Cargo.toml uapi/midland-uapi/Cargo.lock` lo vuelve
# a 0.0.0.
#
# Uso: uapi/set-version.sh   (desde cualquier lado). Pide cargo y jq.
set -euo pipefail
cd "$(dirname "$0")/midland-uapi"
error() {
  echo "::error::$*" >&2
  exit 1
}

v=$(tr -d '[:space:]' <../../VERSION)
[[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || error "la versión '$v' de VERSION no es X.Y.Z ni X.Y.Z-rc.N"
[[ "$(grep -c '^version = "0\.0\.0"$' Cargo.toml)" == 1 ]] ||
  error "uapi/midland-uapi/Cargo.toml tiene que tener una línea version = \"0.0.0\": la versión la pone este script"

sed -i "s/^version = \"0\.0\.0\"\$/version = \"$v\"/" Cargo.toml
cargo update --offline --workspace --quiet
got=$(cargo metadata --format-version 1 --no-deps --locked --offline |
  jq -r '.packages[] | select(.name == "midland-uapi") | .version')
[[ "$got" == "$v" ]] || error "cargo metadata dice que midland-uapi está en '$got', no en $v"
echo "midland-uapi $got (de VERSION)"
