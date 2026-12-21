# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# core-generator/uapi: el generador de la UAPI

**El segundo paso del pipeline** (el repo y el pipeline entero: `../CLAUDE.md`). **`midland-uapi`**, la UAPI del kernel
de Linux en Rust: syscalls, ioctls, constantes y layouts, `no_std` y sin libc. Se genera desde el **IR** que escribe el
primer paso (`../ir`: `UAPI.merged.json`). **uapi/ no lee el kernel: sólo el IR** (William, 2026-12-02: "no dijo que
solo necesitaba el IR?").

Vivió en el repo core-uapi (William, 2026-12-02: midland-uapi era un repo aparte) y el 2026-12-03 entró tal cual a
`uapi/` (desde core-uapi `refactor/crate-real`, 9b0998d), porque los dos generadores son pasos del mismo pipeline con
una sola versión (William). Lo que era de todo el repo (rust-toolchain.toml, rustfmt.toml, deny.toml, LICENSE, docs/)
quedó una sola vez en la raíz; el CI y el CD, en `../.github`.

Es el piso del grafo de core: `uapi ← kernel ← alloc ← rt`.

## Qué hay

**El crate es un crate real del repo, y el generador sólo lo rellena** (William, 2026-12-03: "no tiene sentido escribir
toml en rust si podemos tenerlo en toml... la parte potente es tomar el IR y rellenar ese crate de funcionalidad"):

- `midland-uapi/`: el crate `midland-uapi`. Escrito a mano: `Cargo.toml` (nombre, metadatos de crates.io y
  `[features]`), `src/lib.rs` (los módulos y la doc), `src/arch.rs` (la instrucción `syscall`) y `src/fd.rs` (fds con
  dueño). **`src/gen/` lo escribe el generador y no se versiona** (`.gitignore`): `types.rs`, `raw.rs`, `owned.rs`,
  `consts.rs`, `ioctl.rs`, `disponible.rs`, `meta.rs` (IR_SHA256, KERNEL_REV, los MANIFEST_SHA256*, `nr::CLOSE`) y
  `COVERAGE.json`. Sin `src/gen/` el crate no compila: primero se genera.
- **La versión del crate está en `0.0.0` en el repo, siempre.** Tiene una sola fuente, `../VERSION`, para los dos
  generadores; `set-version.sh` la escribe en `midland-uapi/Cargo.toml` (y rehace con cargo su `Cargo.lock`, y
  verifica con `cargo metadata`) en el CD, antes de empaquetar, y en el CI, para el dry-run: siempre después de las
  pruebas. Así los `Cargo.lock` de `tests/hello` y `tests/disponible`, que registran la versión del crate y corren
  con `--locked`, no cambian nunca.
- **El crate dice de qué IR salió:** `meta::IR_SHA256`, el sha256 del archivo del IR (el de su línea en el
  `SHA256SUMS` de la Release). El generador lo calcula (`src/sha256.rs`: escrito acá, porque el crate `sha2` trae
  `cpufeatures`, que en aarch64 y loongarch64 Linux depende de libc, y `cargo deny` mira todos los targets).
- `lib.rs` incluye cada archivo de `src/gen/` como módulo con `#[path = "gen/x.rs"] pub mod x;`: las rutas públicas
  quedan `midland_uapi::raw`, `midland_uapi::types`, …; cada archivo generado es un módulo de verdad (con su `//!` y
  sus `#![allow]`, que `include!` no admite); y `gen` es palabra reservada en la edición 2024 (`mod gen` pediría
  `r#gen`). `meta.rs` es privado y se reexporta (`pub use meta::*`).
- El generador, el paquete de `uapi/` (`midland-uapi-rust`, el binario por omisión de `cargo run`): el IR →
  `midland-uapi/src/gen/`. Un módulo por cosa (William, 2026-12-03: "si algo tiene rust es bonita modularizacion"):
  - `src/ir.rs`: el IR tipado con structs de `serde`. Un campo que falta o cambia de tipo falla al leer, con su ruta
    (`IR inválido en `syscalls[1]`: missing field `nr``). Los campos que el backend no lee se ignoran: el IR crece sin
    cambiar el schema.
  - `src/emit/`: un módulo por archivo de `src/gen/` (`types`, `syscalls` → raw y owned, `consts`, `ioctls`,
    `disponible`, `meta`). Todo el Rust se arma como tokens con `quote!`.
  - `src/render.rs`: valida cada archivo como Rust con `syn` (si no es Rust válido, falla ruidoso) y lo escribe con
    `prettyplease`; borra y reescribe `src/gen/` entero.
  - `src/features.rs`: las features (abajo) y que un ítem con `gate` sólo use tipos que existen con sus features.
  - `src/tokens.rs` (tipos, literales, docs, `cfg`), `src/ident.rs` (nombres del IR como identificadores),
    `src/coverage.rs` (COVERAGE.json), `src/sha256.rs` (el sha256 del IR).
- **Las features:** `midland-uapi/Cargo.toml` las declara a mano (hoy `audio`, `senales`, `wayland`: una por manifiesto
  de `../ir/manifest/features` además del base). El generador **falla** si el IR trae una que el Cargo.toml no declara
  (su código quedaría bajo un `cfg` que nunca se cumple) **y** si el Cargo.toml declara una que el IR no trae (se
  publicaría vacía). Una feature nueva en `../ir` = una línea nueva en `[features]`, a mano.
- **El @available (`disponible.rs`) sale del IR:** el IR trae `desde` ("MAYOR.MENOR") en cada syscall, constante e
  ioctl que entró después del piso, y `disponibilidad: {piso, versiones}` en la raíz; el `sondeo` de una syscall
  viene de su manifiesto. Una syscall con `desde` y `sondeo` lleva su prueba (`disponible::Clone3`, …) y su función de
  `raw` queda deprecada; una syscall con `desde` sin `sondeo` (hoy `mlock2`, `pkey_free`, `landlock_add_rule`) va sólo
  con su versión en `disponible::desde`, sin prueba y sin deprecar, y el generador avisa: el sondeo no se inventa acá,
  se agrega al manifiesto en `../ir/manifest`. Las constantes e ioctls con `desde` van con su versión en
  `disponible::desde`, bajo su `cfg`. Un IR sin `disponibilidad` (`-Ddisponibilidad=disabled`) falla.
- `targets/x86_64-unknown-linux-midland.json`: el target propio, para las pruebas.
- `tests/fixture.rs` y `tests/fixture-v1.json`: el `cargo test` del generador (rellena una copia del crate desde un IR
  de ejemplo y lo compila; que `meta::IR_SHA256` sea el sha256 del IR; y que falle con features desfasadas, un campo
  que falta o un IR sin disponibilidad).
- `tests/hello` y `tests/disponible`: paquetes aparte que dependen de `midland-uapi/` (ya generado) y compilan para el
  target propio.
- **Lo de Vulkan queda tal cual** (`src/bin/vulkan.rs`, `src/bin/vk_oracle.rs`, `manifest/midland-vk.manifest`;
  William: "vulkan aun no se toca queda roto"). Compila (usa `src/ident.rs`), pero no está en las pruebas. **Abierto:**
  dónde va `midland-vk.manifest`. William, 2026-12-02: "el manifiesto de midland-vk.manifest debiera estar en
  generator, no? y ser una feature de la uapi. como audio.. u el resto. pero es interesante por que vulkan no hace parte
  de la uapi. por ahora dejalo aca mientras decidimos".

**El workspace.** En core-uapi no había (William, 2026-12-02: "soy yo al unico que le parece estupido un workspace de un
solo crate?"): era un solo paquete. En core-generator hay varios paquetes de Rust (ir/src/merge, ir/src/oracle, ir/src/since y este
generador), así que van en el workspace de la raíz (`../Cargo.toml`), con un solo `Cargo.lock` y el `[profile]` de la
raíz. El crate (`midland-uapi/`) y cada prueba de `tests/` quedan fuera, cada uno con un `[workspace]` vacío (un
`exclude` en la raíz no alcanza: están debajo de `uapi/`, que es miembro): cada uno se compila desde su carpeta (o con
`--manifest-path`), y el generador compila aunque `midland-uapi/src/gen/` no exista.

**Medido el 2026-12-03** (con el IR de core-generator `main` 9b03242, `-Dextraer=enabled`, en core-uapi): `types.rs`,
`raw.rs`, `owned.rs`, `consts.rs` e `ioctl.rs` del generador modular son iguales, como árbol de sintaxis (`syn`, sin
docs), a los del `main.rs` anterior con `disponibilidad.tsv`; `meta.rs` tiene las mismas constantes que el `lib.rs`
generado de antes. `disponible.rs`: las 14 pruebas son las mismas (versión, nr y sondeo), `disponible::desde` pasó de
69 entradas (las de la tabla, todas con la misma versión) a 1473 (1377 constantes, 93 ioctls, 3 syscalls sin sondeo).
**Medido otra vez el 2026-12-03, ya en `uapi/`**, con el IR de la Release v0.1.0-rc.1: `src/gen/` es igual, texto a
texto, al que genera core-uapi `refactor/crate-real`, salvo `meta.rs`, que suma `IR_SHA256` (dos líneas).

## Comandos

Sin justfile: cada cosa con su herramienta (William, 2026-12-02: "quiero que just .. no remplace cargo .. meson..").
Desde `uapi/`:

```bash
# src/gen/ del crate, desde el IR (ir/build/UAPI.merged.json, el artifact `ir` del CI, o una Release)
cargo run --release --locked -- /ruta/a/UAPI.merged.json midland-uapi

# el generador
cargo fmt --check -p midland-uapi-rust && cargo clippy -p midland-uapi-rust --all-targets --locked -- -D warnings
cargo test -p midland-uapi-rust --release --locked   # rellena una copia del crate desde el IR de ejemplo, y que compile

# el crate, ya generado
(cd midland-uapi && cargo clippy --all-targets --all-features --locked -- -D warnings)
./set-version.sh                                       # la versión de ../VERSION (deja Cargo.toml y Cargo.lock cambiados)
(cd midland-uapi && cargo publish --dry-run --locked --allow-dirty)   # no publica nada (--allow-dirty: ver Trampas)
git checkout midland-uapi/Cargo.toml midland-uapi/Cargo.lock          # de vuelta a 0.0.0

# con el crate generado (piden rust-src: rustup component add rust-src)
(cd tests/hello && RUSTC_BOOTSTRAP=1 cargo run --release --locked)
(cd tests/hello && RUSTC_BOOTSTRAP=1 cargo build --release --locked --features compile_fail_demo)   # tiene que fallar: E0382
(cd tests/disponible && RUSTC_BOOTSTRAP=1 cargo run --release --locked)

# sin libc: ninguna libc en el código de Rust, ni transitiva (../deny.toml), desde la raíz del repo
for m in Cargo.toml uapi/midland-uapi/Cargo.toml uapi/tests/hello/Cargo.toml uapi/tests/disponible/Cargo.toml; do
  cargo deny --manifest-path $m check bans
done
```

**Las pruebas:**
- `cargo test`: rellena una copia del crate (lo escrito a mano de `midland-uapi/`) desde un IR de ejemplo
  (`tests/fixture-v1.json`) y verifica que compile, sin features y con todas. No necesita el IR real.
- `hello`: un binario `no_std` que usa sólo el crate (fd con dueño, Drop cierra, errno tipado); con
  `compile_fail_demo` no compila (E0382: usar un fd ya cerrado).
- `disponible`: el @available en el kernel de la máquina y en uno viejo simulado con seccomp.
- `hello` y `disponible` se corren desde su carpeta: así cargo lee su `.cargo/config.toml` (el target propio y
  `build-std`), que pide `RUSTC_BOOTSTRAP=1`. Consumen `midland-uapi/` con su `src/gen/` ya generado, en 0.0.0.

## Trampas

- **Rust, el toolchain:** está fijado en `../rust-toolchain.toml` (1.98.1 con `rust-src`); rustup lo busca hacia
  arriba desde donde se corre, así que vale en `uapi/`, en `midland-uapi/` y en `tests/`.
- **Rust, target propio:** necesita `RUSTC_BOOTSTRAP=1`. El crate no trae config de Cargo: quien lo compila para el
  target propio pasa `--target targets/…json` y `-Zbuild-std`, como `tests/hello/.cargo/config.toml`.
- **`cargo fmt` en `midland-uapi/`** reformatea `src/gen/` (que formatea `prettyplease`, no rustfmt): ahí se mira sólo
  lo escrito a mano.
- **`cargo package`/`publish` y `src/gen/`:** `src/gen/` está en el `.gitignore`, y cargo deja afuera lo ignorado salvo
  que el `Cargo.toml` lo pida en `include` (por eso `include = ["Cargo.toml", "src/**/*.rs"]`). Y como `src/gen/` no
  está en git (y `set-version.sh` cambia el Cargo.toml y el Cargo.lock), cargo lo ve como cambios sin commitear:
  `cargo package`/`publish` piden `--allow-dirty` (medido el 2026-12-03: el `.crate` lleva los 7 archivos de
  `src/gen/`; el IR no va en el crate).
- **`set-version.sh` deja el árbol cambiado:** en local, `git checkout midland-uapi/Cargo.toml midland-uapi/Cargo.lock`
  lo vuelve a 0.0.0. Si el Cargo.toml no dice `version = "0.0.0"`, falla.
