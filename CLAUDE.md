# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# midlanx/core-generator

**La UAPI de Linux para Midland, en un pipeline de dos generadores.** Lo decidió William el 2026-12-03: hay dos
generadores en un repo, y son pasos del mismo pipeline, con **una sola versión**:

1. **`ir/`, el generador del IR** (`ir/CLAUDE.md`): el kernel fijado (`ir/linux`) y los manifiestos
   (`ir/manifest`) → `UAPI.merged.json`, el IR, con la disponibilidad (`desde`) de cada ítem. C23 con libclang
   (`ir/src/extract`) y Rust (`ir/src/merge`, `ir/src/since`, `ir/src/oracle`), con Meson (el proyecto es `ir/`).
   También instala los headers de la UAPI en C (`make headers_install`) del mismo kernel fijado y verifica el IR
   contra ellos (abajo, "Una sola UAPI").
2. **`uapi/`, el generador de la UAPI** (`uapi/CLAUDE.md`): el IR → el crate `midland-uapi` (`uapi/midland-uapi`), que
   se publica en crates.io. Rust (`quote`, `syn`, `prettyplease`). No lee el kernel: sólo el IR.

Antes eran dos repos: core-generator (el IR, en su raíz) y core-uapi (el crate). El 2026-12-03 lo de core-generator
pasó a `ir/` con `git mv` (la historia de cada archivo sigue) y core-uapi entró tal cual a `uapi/` (desde su rama
`refactor/crate-real`, 9b0998d). El interior de cada uno no se reestructuró.

## Qué hay en la raíz, y por qué

Lo que es de todo el repo, una sola vez:
- `VERSION`: la única fuente de la versión, `X.Y.Z` o `X.Y.Z-rc.N` (ver abajo).
- `Cargo.toml` y `Cargo.lock`: el workspace de Rust de los dos generadores (`ir/src/merge`, `ir/src/oracle`,
  `ir/src/since` y `uapi`),
  porque son varios paquetes y comparten dependencias. El crate `uapi/midland-uapi` y `uapi/tests/{hello,disponible}`
  quedan fuera (cada uno con un `[workspace]` vacío): el crate no compila hasta que se genera, y las pruebas compilan
  para el target propio. Meson compila de ahí sólo merge, oracle y since (`-p`).
- `rust-toolchain.toml` (1.98.1 con rust-src): rustup lo busca hacia arriba, así que vale en todo el repo, incluidos
  `uapi/midland-uapi` y `uapi/tests/*`; Meson lo lee para el toolchain de cargo. `rustfmt.toml` y `deny.toml` (ninguna
  libc, ni transitiva): de los dos generadores y del crate. Eran iguales en los dos repos.
- `README.md`, `CLAUDE.md`, `LICENSE` (MPL-2.0, igual en los dos repos), `docs/` (los PoC, iguales en los dos repos),
  `.gitignore` (lo común; `uapi/.gitignore` suma `src/gen/`), `.gitmodules` (el submódulo en `ir/linux`) y `.github/`.

En `ir/` y no en la raíz: `.clang-format`, `.clang-tidy` y sus `-include` (Meson los busca en la raíz del proyecto, que
es `ir/`, y sólo hay C ahí), `meson.build` y `meson_options.txt`.

## Una sola UAPI: lo que ven C y Rust sale del mismo kernel

William, 2026-12-21: "una sola UAPI" (lo que ven C y Rust sale del mismo kernel fijado y no puede divergir) "y reusar
lo que ya tiene la uapi en la libc, y no que la libc sea una duplicación de la uapi + posix". El camino: **la UAPI en C
se VERIFICA contra el IR, no se genera desde él** (generarla desde el IR queda como mejora futura). Que el sysroot no
tenga headers de Linux no es un requisito.

- **Los headers en C, en el release** (`UAPI.headers.tar.zst`): `make headers_install` del mismo kernel fijado y el
  mismo commit que el IR (el target `kernel-headers` de `ir/kernel/meson.build`), en un tarball reproducible con
  `include/` adentro (`ir/kernel/headers-tar.sh`: orden por nombre, dueño 0, permisos normalizados, fecha de cada archivo
  = la del commit del kernel, tar en formato gnu, zstd en un hilo). Va por todo el camino del IR: el build
  (`ir/build/kernel/UAPI.headers.tar.zst`), `ir-out` (la caché y el artifact `ir`), `ir-de-release.sh` y los assets del
  release con su línea en `SHA256SUMS`. La versión de zstd es una entrada (`zstd vX.Y.Z` en `UAPI.inputs`): con otra
  versión de zstd los mismos headers dan otros bytes.
- **El oráculo** (`ir/src/oracle`, `midland-ir-oracle`): compara el IR con esos headers con clang y falla si divergen.
  Es el que garantiza "no puede divergir". Los detalles y las cifras, en `ir/CLAUDE.md`.
- **La libc** (`libc/rt`, los overlays y el C de libmidland-c) toma las constantes y los números de syscall de
  `midland-uapi` (Rust) o incluye el header del kernel (C); si no puede (choque con LLVM libc), la copia queda verificada
  contra el kernel por un test, con el porqué escrito. Eso vive en el repo de la libc, no acá.

## El pipeline

```
ir/linux + ir/manifest ──ir/extraer.sh──> UAPI.merged.json ──uapi (midland-uapi-rust)──> uapi/midland-uapi/src/gen/
                         │                (+ UAPI.inputs)                                  └─ cargo package ─> .crate
                         └─ headers_install ─> UAPI.headers.tar.zst   (el oráculo compara los dos: meson test)
```

```bash
git submodule update --init --checkout --depth 1 ir/linux     # el kernel fijado (update = none)
CC=clang ir/extraer.sh                                         # el IR: ir/build/UAPI.merged.json (todo, con `desde`)
(cd uapi && cargo run --release --locked -- ../ir/build/UAPI.merged.json midland-uapi)   # el crate
cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked   # los dos generadores
```

El resto de los comandos, en `ir/CLAUDE.md` y `uapi/CLAUDE.md`.

## La versión: una sola, `VERSION`

William eligió la opción B: una sola fuente, `VERSION`. El IR la lleva como versión del proyecto Meson
(`files('../VERSION')`). El `Cargo.toml` del crate queda **siempre en `version = "0.0.0"`** en el repo, con un
comentario que lo dice; `uapi/set-version.sh` le escribe la de `VERSION` **después de las pruebas y antes de
empaquetar** (el CD, y el CI para el `cargo publish --dry-run`), rehace con cargo el `Cargo.lock` del crate y verifica
con `cargo metadata` que el paquete quedó con esa versión. Con 0.0.0 en el repo, los `Cargo.lock` de
`uapi/tests/hello` y `uapi/tests/disponible` (que registran la versión del crate y corren con `--locked`) no cambian
nunca. **Publicar es subir `VERSION` en un PR.**

Una Release por versión, con tag `vX.Y.Z` (sin prefijo; `X.Y.Z-rc.N` es pre-release), con `UAPI.merged.json` (el IR),
`UAPI.inputs` (sus entradas), `UAPI.headers.tar.zst` (los headers de la UAPI en C del mismo kernel; v0.1.0-rc.1 no lo
tiene), `midland-uapi-X.Y.Z.crate`, `midland-uapi.inputs` (las entradas del crate) y `SHA256SUMS`. El IR **no** va dentro del crate: el crate lleva `meta::IR_SHA256`, el sha256 del IR del que salió (el
de su línea en `SHA256SUMS`).

## Cada paso, por el hash de su contenido: no reprocesar lo que ya se hizo

Lo que más le importa a William: "no reprocesar lo que ya se hizo". Las entradas de cada paso se escriben en un
archivo corto, una línea por entrada; el sha256 del archivo es el hash del paso. El contenido de los archivos lo hashea
`hashFiles()` de Actions, sin un script propio (William, 2026-12-04: en el PR #9 era `entradas.sh`, con un `file <sha256>
<ruta>` por archivo y la clausura de dependencias del `Cargo.lock` en awk; se cambió porque repetía lo que Actions ya
trae y no inspiraba confianza).

- **El IR** (`UAPI.inputs`, en `.github/workflows/ir.yml`): `llvm` (la versión del paquete libclang1-23 de
  apt.llvm.org que se instala: el IR guarda la de libclang en `extractor.libclang`), `zstd` (la versión de zstd: la
  usa el tarball de los headers), `kernel` (el commit fijado de
  `ir/linux`), `rutas` (el sha256 de `git ls-files` de esos archivos) y `archivos` (`hashFiles()` de `ir/` sin el
  kernel, más `Cargo.toml`, `Cargo.lock` y `rust-toolchain.toml`). Los `.md` y `docs/` no cuentan. Las rutas van
  aparte porque `hashFiles()` mira sólo el contenido, y el IR guarda la ruta de cada manifiesto. Va el `Cargo.lock`
  entero: subir una dependencia sólo del generador de la UAPI también vuelve a extraer el IR (una vez, ~2–4 min).
- **El crate** (`midland-uapi.inputs`, en `.github/actions/crate`): `ir <sha256 del IR>`, `rutas` y `archivos` de
  `uapi/` (sin `src/gen/`, `target/` ni `.md`) y lo común del workspace. Se calcula antes de generar y de poner la
  versión. El crate registra en su `meta` el sha256 del IR (`IR_SHA256`).

`hashFiles()` existe sólo dentro de Actions: el hash no se calcula en local.

**Dónde se graba el hash del IR: en `UAPI.inputs`, un asset de la Release** (y en la caché y el artifact, al lado del
IR), **no dentro del IR**. Así el IR sigue siendo una función de su contenido (el de este PR es byte a byte el de
v0.1.0-rc.1), el hash se puede comparar sin bajar el IR (la API de GitHub da el sha256 de cada asset, `digest`), y
el archivo dice qué kernel y qué LLVM entraron, no sólo un número.

**La reutilización** (`.github/workflows/ir.yml`): con el hash de las entradas del IR, en orden: (1) la caché de
Actions con clave `ir-<hash>`; (2) una Release cuyo `UAPI.inputs` tenga ese sha256
(`.github/scripts/ir-de-release.sh --hash`); (3) si no está en ninguna, la extracción (`ir/extraer.sh`). Lo que sale de
(2) o (3) se guarda en la caché con esa clave. El alcance de la caché (documentación de GitHub, "Dependency caching",
restricciones de acceso, leída el 2026-12-03): un run puede restaurar cachés de su rama y de la rama por omisión, y un
PR también las de su rama base; una caché hecha en un PR es de `refs/pull/N/merge` y "cannot be restored by the base
branch or other pull requests targeting that base branch"; una caché sin usar en 7 días se borra, y el repo tiene 10
GB. Por eso `ir.yml` corre también en cada push a `main` que cambia las entradas del IR: deja el IR de `main` en la
caché de `main`, que leen todos los PR y el CD. Y las Releases no vencen: si el IR de `main` es el de la última
Release, se reutiliza de ahí aunque la caché se haya borrado. No se reutiliza el artifact de un PR desde `main`: GitHub
aísla las cachés de los PR justamente para que un PR no envenene lo que usa `main`.

## Cómo se trabaja el repo: GitHub Flow

El repo vive en [github.com/midlanx/core-generator](https://github.com/midlanx/core-generator). Arrancó el 2026-12-02
sin la historia de GitLab (William: "van sin historia. empiezan como están ahora los repos").

**GitHub Flow** (William, 2026-12-02: "me gustaria que en github pues usaramos github flow. claramente"):
- `main` protegida: todo entra por PR con el CI en verde; nadie hace push directo ni force push. **Los PR los une
  William**, nunca un agente. Lo que entra a `main` es publicable.
- Una rama por cambio, desde `main`, con nombre `tipo/descripcion`, y un PR. Commits y títulos de PR con Conventional
  Commits (tipo en inglés, descripción y cuerpo en español, con el porqué).

**El CI** (`.github/workflows/ci.yml`) corre **sólo en los PR**: el ruleset de `main` exige la rama al día con `main`,
así que el PR prueba exactamente lo que queda en `main` y el merge no lo repite. Imagen
`docker.io/library/rust:1.98.1-slim-trixie`, con **LLVM 23 de apt.llvm.org** en los jobs de C
(`.github/actions/llvm`; William, 2026-12-02: "usemos la 23"). En etapas, y el job `cambios` (git diff contra la base
del PR, sin actions de terceros: la org permite sólo las de GitHub y las verificadas) decide qué corre:
- `cambios`: `ir=true` si cambia `ir/`, `ir.yml`, las actions `llvm`/`kernel-sparse`, `ir-de-release.sh` o lo común
  (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `rustfmt.toml`, `deny.toml`, `ci.yml`);
  `uapi=true` si cambia `uapi/`, `VERSION`, las actions `crate`/`cargo-deny` o lo común. Los `.md` no cuentan.
- **La etapa del IR** (si `ir`): `ir-rust` (fmt, clippy y test de merge, oracle y since), `ir-formato` (clang-format-check),
  `ir-lint` (clang-tidy; los avisos de clang-tidy 23 quedan como avisos), `ir-pruebas` (matriz: `extract-unit` y
  `extract-integracion`, con el JUnit como artifact) e `ir-cobertura` (llvm-cov). El oráculo contra los headers de C
  **no corre en los PR**: corre con la extracción (`ir/extraer.sh` llama a `meson test`, que incluye `oraculo` y `tarball`),
  y el CI no extrae. La extracción está en `.github/workflows/ir.yml`: la corre su disparador `push` a `main` (si cambian
  las rutas de `ir/`) y el job `ir` del CD (`cd.yml`), y sólo cuando las entradas del IR no están en la caché ni en una
  Release (lo que se reutiliza ya lo pasó).
- `ir-extraer` (si `ir` o `uapi`; llama a `ir.yml`): el IR por su hash (caché, Release o extracción), como artifact
  `ir`. Si sólo cambió `uapi/`, sus entradas son las de `main` y el IR sale de la caché de `main` o de una Release, sin
  extraer.
- **La etapa de la UAPI**: `uapi-generador` (si `uapi`: fmt, clippy y test del generador, con el IR de ejemplo),
  `cargo-deny-sin-libc` (si `ir` o `uapi`: el workspace) y `uapi-crate` (si `ir` o `uapi`, después de `ir-extraer`, con
  su artifact: `.github/actions/crate` genera `src/gen/`, clippy del crate sin features, con cada una y con todas,
  `tests/hello`, `tests/hello` con `compile_fail_demo` que **tiene que fallar y sólo por E0382**, `tests/disponible`,
  `cargo deny` del crate y de `tests/`, la versión de `VERSION` y `cargo publish --dry-run`).
- `version`: falla si `VERSION` no tiene formato válido. Que su tag ya exista es lo normal (un PR no sube la
  versión; se sube sólo para publicar): eso sólo se informa, sin error ni aviso.

**Sin smoke.** Antes, `smoke-extraer` extraía un manifiesto mínimo (`ir/manifest/smoke.manifest`, William: "el smoke
test es el de CD y necesitamos algo mas simple") y el CD la extracción completa. William cuestionó que repitieran
trabajo ("lo que genera el smoke test ya es lo que prácticamente genera el CD"). Con la reutilización por hash, el PR
hace la extracción completa (`ir/extraer.sh`, la misma del CD), y sólo cuando cambian las entradas del IR: así la etapa
de la UAPI se prueba con el IR real, y el smoke no servía para eso (el generador de la UAPI falla si el IR no trae las
features que declara el crate; el smoke traía sólo wayland). Medido en GitHub (2026-12-03): el job `smoke-extraer`
tardaba 1 min 43 s (`meson compile`, 54 s) y el `extraer` del CD 3 min 53 s (`meson compile`, 180 s): la completa
cuesta ~2 min más, una vez por cambio de las entradas del IR; después se reutiliza. En local (podman, la imagen del
CI, el kernel en sparse): el job entero 2 min 24 s, la extracción ~107 s.

**El kernel en sparse** (`.github/actions/kernel-sparse`, `ir/kernel/sparse-checkout.sh`): ver `ir/CLAUDE.md`. El fetch
y el checkout van sin `-q` (el log muestra el progreso), cada intento con `timeout` y hasta 3 intentos, y el paso lleva
`timeout-minutes: 25` (una vez se colgó 208 s en GitHub sin mostrar nada).

**El CD** (`.github/workflows/cd.yml`) corre en un push a `main` que cambia `VERSION` o el propio `cd.yml`, o a mano
(`workflow_dispatch`: todo, en cualquier rama, sin publicar). Jobs:
- `preparar`: lee `VERSION` y mira qué falta de esa versión: el crate en crates.io (el índice sparse,
  `index.crates.io/mi/dl/midland-uapi`) y el tag `vX.Y.Z`. Publica si es un push a `main` y falta alguno; hace sólo lo
  que falta (si falló a la mitad, se vuelve a correr).
- `ir` (`ir.yml`): el IR por su hash. Si la Release de la versión ya existe (falta sólo el crate), su IR ya está
  publicado y el crate sale de ése (`ir-de-release.sh --tag`), sin mirar el hash.
- `uapi`: lo mismo que `uapi-crate` del CI (la misma action), `cargo package`, y el artifact `crate`: el `.crate`, su
  sha256, `midland-uapi.inputs` y lo que el `.crate` lleva y el commit no (`src/gen/`, el Cargo.toml y el Cargo.lock
  con la versión).
- `publicar`, con **`environment: release`** (la aprobación de William), si el crate no está en crates.io: no genera ni
  cambia nada. `cargo publish` no sube un `.crate` ya armado (lo arma él), así que restaura del artifact lo que el
  `.crate` lleva, vuelve a empaquetar desde el mismo commit y exige el mismo sha256 (cargo package es determinista:
  medido el 2026-12-03, dos empaquetados dan `912dc1fa…`), publica, y compara el sha256 con el `cksum` que crates.io
  registró en su índice: lo publicado es, byte a byte, el `.crate` que se probó.
- `release`: después de crates.io, el tag `vX.Y.Z` sobre el commit del push y la Release con el IR, `UAPI.inputs`,
  `UAPI.headers.tar.zst`, el `.crate`, `midland-uapi.inputs` y `SHA256SUMS`, con notas generadas. Antes verifica el `.crate` contra el `cksum` de
  crates.io. Si la Release ya existía, le suma lo que no tiene y reemplaza `SHA256SUMS` por uno con las mismas líneas de
  antes más las nuevas (la línea del IR tiene que ser la misma). **El crate va primero:** una versión publicada en
  crates.io no se puede volver a subir, así que el tag y la Release quedan sólo si crates.io la aceptó.

**El token de crates.io:** la primera publicación de un crate nuevo no puede usar Trusted Publishing (el crate tiene
que existir en crates.io para configurarlo), así que va con el secreto **`CARGO_REGISTRY_TOKEN` del environment
`release`**. Si el secreto existe, se usa; si no, `publicar` usa **Trusted Publishing** (OIDC, `id-token: write`):
`rust-lang/crates-io-auth-action` (fijada por SHA, v1.0.6) cambia el token OIDC del job por uno de crates.io de corta
duración y lo revoca al terminar. La org la permite: deja actions de GitHub y de publishers verificados
(`gh api orgs/midlanx/actions/permissions/selected-actions`: `verified_allowed: true`), y `rust-lang` es publisher
verificado. Para pasar a Trusted Publishing después de la primera versión: en crates.io, en el crate, agregar el
publisher de GitHub (`midlanx` / `core-generator`, workflow `cd.yml`, environment `release`) y borrar el secreto.

Los secretos los vigila el secret scanning de GitHub. Las actions van fijadas por SHA (la org lo exige); Dependabot
(`.github/dependabot.yml`) propone las actualizaciones de las actions y de Cargo (el workspace, el crate y `tests/`).

## Convenciones

- Docs y commits en español, con el porqué; código e identificadores en inglés.
- Los docs distinguen lo **medido** (con fuente o comando) de la **inferencia** (marcada como tal).
- Nada entra sin test. Sin justfile: cada cosa con su herramienta (Meson, Cargo).
- Nunca `git commit -a` ni `git add -A`: rutas explícitas. Nunca `push --force`.
