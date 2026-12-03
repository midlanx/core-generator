# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# midlanx/core-generator

Dos proyectos en un repo, separados por dominio:

- **El generador** (`src/`, `manifest/`, `kernel/`): lee el kernel de Linux fijado con libclang y publica el **IR**,
  un JSON versionado (`UAPI.merged.json`) con lo que piden los manifiestos (syscalls, ioctls, constantes y structs),
  cada ítem con la feature que lo pide (`gate`).
- **midland-uapi** (`midland-uapi/`): consume el IR y escribe el crate Rust `midland-uapi`, `no_std` y sin libc, que se
  publica en crates.io. No es parte del generador: sólo lee su salida.

Lo que decidió William:
- El generador como repo aparte (2026-12-01: "no veo descabellada la idea de que el generador sea un repo aparte..
  vamos ha hacerlo asi").
- **Sólo se procesa lo que piden los manifiestos** ("LO QUE NO PIDE MIDLAND NO SE PROCESA"). El IR no es la UAPI
  entera: es lo que necesita la plataforma. Pedir algo nuevo del kernel es un PR a este repo: se agrega al manifiesto
  base o al de una feature (audio, senales, wayland…).
- **Por dominio, no por lenguaje** (2026-12-02: "me sirve mas ver por dominio que por lenguaje").
- **midland-uapi en este mismo repo, como proyecto aparte** (2026-12-02: "que lo usamos en el mismo repo si.. pero
  porque putas lo va a meter en el SRC no cree backends!!! cree midland-uapi y ya"). Antes vivía en core/uapi.
- **El crate se genera con `quote`, `syn` y `prettyplease`** (2026-12-02: "hagale solo con syn quote y pretty
  please"), no con texto.

## Qué hay

**El generador.** Un proyecto Meson en la raíz con C23 y Rust:
- `src/extract/`: C23 con libclang (antes `frontend/`, y antes `extractor/`). Lee los `.c` del kernel que nombran los
  manifiestos con las banderas reales de kbuild y emite un IR por manifiesto. El binario es `midland-c-ir`. La lógica
  pura (evaluador de macros, ioctls, modelo del análisis, manifiesto, tabla de syscalls, JSON) está en la biblioteca
  `extract-puro`, sin libclang; los adaptadores de libclang, en `extract-adaptador`. Pruebas en `src/extract/tests/`.
- `src/merge/`: Rust. `midland-ir-merge` junta la base y las features en un solo IR (`UAPI.merged.json`, lo que se
  publica), cada ítem con su `gate`.
- `manifest/`: `base.manifest` y una feature por manifiesto en `features/` (audio, senales, wayland).
- `kernel/`: kbuild (`kernel/meson.build`), `kernel/kernel.config` (allyesconfig con `kernel.config` encima, fuera del
  árbol, `LLVM=1`) y `kernel/sparse-checkout.sh` (los patrones del kernel en sparse, para el CI).
- `linux`: el submódulo del kernel fijado (`update = none`).

**midland-uapi** (`midland-uapi/`):
- `src/main.rs` (`midland-uapi-rust`): el IR → el crate, en `<builddir>/midland-uapi/crate`. Cada archivo del crate
  (`types.rs`, `raw.rs`, `owned.rs`, `consts.rs`, `ioctl.rs`, `disponible.rs`, `lib.rs`) se arma como tokens con
  `quote!`, se valida como un archivo de Rust con `syn` (si no es Rust válido, falla ruidoso) y se escribe con
  `prettyplease`. Las plantillas escritas a mano (`templates/arch.rs`, `templates/fd.rs`) se validan con `syn` y se
  copian tal cual, con sus comentarios. El `Cargo.toml` del crate es TOML y va como texto.
- `src/bin/clang.rs` (`midland-uapi-clang`): la prueba del crate contra clang. Arma dos programas, uno en C (cada
  macro evaluada por clang con nolibc) y uno en Rust (el crate, también con `quote`), y compara lo que imprimen.
- `disponibilidad.tsv`: el @available (desde qué versión del kernel existe cada syscall o ítem que usa Midland).
- `targets/x86_64-unknown-linux-midland.json`: el target propio, para las pruebas.
- `tests/`: `fixture.rs` y `fixture-v1.json` (cargo test: el crate desde un IR de ejemplo, y que compile);
  `hello` y `disponible` (paquetes que consumen el crate generado, para el target propio); `arranque.c` (el
  arranque del programa de Rust de la comparación).

**Medido el 2026-12-02:** el crate generado con `quote`/`syn`/`prettyplease` es igual, como árbol de sintaxis, al que
generaba el backend de texto de core/uapi, en los 7 archivos (~122.000 tokens). Sólo cambian los textos de doc
actualizados y las comas finales que agrega `prettyplease`.

**Lo de Vulkan no está acá:** quedó en core/uapi de GitLab, sin tocar (William: "vulkan aun no se toca queda roto").

Pendiente: la disponibilidad por versión del kernel calculada por el generador (hoy es `disponibilidad.tsv`, a mano).

## Comandos

```bash
git submodule update --init --checkout --depth 1 linux   # el kernel fijado (el submódulo tiene update = none)
CC=clang meson setup build                               # una vez
meson compile -C build                                   # el IR (build/UAPI.merged.json) y el crate (build/midland-uapi/crate)
meson test -C build                                      # todas las pruebas
meson test -C build --suite extract-unit                 # las pruebas unit de src/extract (sin el kernel)
meson test -C build --suite extract-integracion          # libclang sobre C escrito en la prueba
meson test -C build --suite midland-uapi                 # hello, disponible y el crate contra clang (con el kernel)
meson test -C build 'unit cexpr' --print-errorlogs       # una sola prueba
ninja -C build clang-format-check                        # formato (clang-format; `clang-format` lo aplica)
ninja -C build clang-tidy                                # lint (`clang-tidy-fix` aplica los arreglos)
cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked   # src/merge, midland-uapi
```

Las pruebas de midland-uapi compilan para el target propio con `build-std`: piden `rustup component add rust-src`.
`hello` y `disponible` corren con `--locked` contra su `Cargo.lock`, que fija la versión del crate: **el PR que sube
`VERSION` regenera esos locks** (`cargo update -p midland-uapi --manifest-path midland-uapi/tests/<x>/Cargo.toml`,
con el crate generado); si no, el CI falla.

Sin el kernel (`-Dextraer=disabled`) sólo se compilan src/extract, src/merge, midland-uapi y las pruebas que no lo
piden. cargo corre con `-C /` desde Meson, para no ver el `[patch]` del árbol `~/midland2`. El proyecto compila por
omisión con `-Werror`, ASan y UBSan (`meson.build` de la raíz); la cobertura del CI usa otro builddir con
`-Db_sanitize=none`.

## Cómo fluye el IR

El `meson.build` de la raíz arma la cadena completa (sólo con `extraer` activo):
1. Lee las líneas `src`/`tu` de todos los manifiestos y le pide a kbuild (`kernel/meson.build`) que compile sólo esos
   `.o`, fuera del árbol en `build/kernel`, para tener sus banderas reales en `compile_commands.json` y la tabla de
   syscalls.
2. `midland-c-ir` corre una vez por manifiesto (`build/UAPI.json`, `build/UAPI-<feature>.json`). Si falta un ancla, falla
   con mensaje: nunca emite menos en silencio; las fuentes que no aportan nada quedan registradas en el IR.
3. `midland-ir-merge` junta todo en `build/UAPI.merged.json`: la base primero y en su orden (`gate` vacío), después lo
   de cada feature; si la base y una feature piden el mismo ítem, tiene que ser idéntico. Los tipos anónimos se
   identifican por su estructura (`anon_<feature>_<n>` si la base no tiene uno igual). El schema es `midland-uapi/1`.
4. midland-uapi (`midland-uapi/meson.build`) escribe el crate desde ese IR y `disponibilidad.tsv`.

Formato del manifiesto (una directiva por línea, `#` comenta): `src` (.c con syscalls), `syscall` (nombre o patrón con
`*`), `tu` (.c que aporta las banderas para leer los headers), `header` (sus `#define` enteros, ioctls y
structs/unions), `exclude` (patrón). **Una feature nueva** es `manifest/features/<x>.manifest` **más** agregarla a la
lista `features` del `meson.build` de la raíz. Los comentarios de los manifiestos todavía nombran `just uapi-ui`,
`extractor/` y core/uapi: son de antes de la mudanza.

En src/extract, lo que se pueda probar sin libclang va en `extract-puro` con su prueba `unit_<x>.c` (TAP, sin
archivos ni procesos); los adaptadores sólo traducen cursores de libclang a esa parte pura y se prueban en
`integ_libclang.c` con C escrito en memoria. Las pruebas nuevas se registran en `src/extract/tests/meson.build`.

## Cómo se trabaja el repo: GitHub Flow

El repo vive en [github.com/midlanx/core-generator](https://github.com/midlanx/core-generator). Arrancó el 2026-12-02
sin la historia de GitLab (William: "van sin historia. empiezan como están ahora los repos").

**GitHub Flow** (William, 2026-12-02: "me gustaria que en github pues usaramos github flow. claramente"):
- `main` protegida: todo entra por PR con el CI en verde; nadie hace push directo ni force push. **Los PR los une
  William**, nunca un agente.
- Una rama por cambio, desde `main`, con nombre `tipo/descripcion` (`feat/`, `fix/`, `refactor/`, `ci/`, `docs/`,
  `chore/`, `revert/`), y un PR. Commits y títulos de PR con Conventional Commits. Lo que entra a `main` es
  publicable.
- La versión tiene una sola fuente: `VERSION`, `X.Y.Z` o `X.Y.Z-rc.N` para un release candidate. Es la del IR y la del
  crate: salen juntos.

**El CI** (`.github/workflows/ci.yml`) corre **sólo en los PR**: el ruleset de `main` exige la rama al día con `main`,
así que el PR prueba exactamente lo que queda en `main` y el merge no lo repite. Corre en la imagen
`rust:1.98.1-slim-trixie`, con LLVM 19 (`.github/actions/llvm19`): la versión de clang-format y clang-tidy que vale es
la del CI. Jobs:
- `rust-fmt-clippy-test`: `cargo fmt --check`, `cargo clippy -D warnings` y `cargo test` del workspace (src/merge y
  midland-uapi, con el fixture);
- `extract-formato` (clang-format-check), `extract-lint` (clang-tidy), `extract-pruebas` (las suites `extract-unit`
  y `extract-integracion`, con el JUnit como artifact) y `extract-cobertura` (llvm-cov: el reporte en el resumen
  del job y el lcov como artifact);
- `cargo-deny-sin-libc`: ninguna libc en el código de Rust, ni transitiva (`deny.toml`), en el workspace. Los paquetes
  de prueba de midland-uapi dependen del crate generado: los revisa `meson test` en `smoke-extraer` (`sin libc …`);
- `version` (en el PR, aviso): `VERSION` con formato válido, y si su tag ya existe;
- `smoke-extraer`: de punta a punta con el kernel en **sparse checkout**: extrae, genera el crate y corre `meson test`
  (el generador y midland-uapi). Sólo si el cambio toca lo que cambia el IR o el crate (lo decide el job `cambios`:
  `manifest/`, `src/`, `kernel/`, `midland-uapi/`, `VERSION`, el kernel fijado, el build); un PR de docs no baja el
  kernel. El IR y el crate quedan como artifact (`smoke`).

**El kernel en sparse** (`kernel/sparse-checkout.sh` y `.github/actions/kernel-sparse`): medido el 2026-12-02 con
strace, la extracción abre 4.358 archivos del kernel (29 MB de 1,6 GB): los `Kconfig`/`Makefile`/`Kbuild` de todo el
árbol (allyesconfig los lee todos), `include/`, `arch/x86/`, `scripts/`, lo de kbuild en `tools/`, y los `.c` de los
manifiestos con sus headers. Los patrones cubren eso con margen por carpeta (~15.400 archivos) y el IR sale idéntico
byte a byte al del kernel completo. Se baja el mismo commit del espejo de GitHub (`torvalds/linux`), con `--depth 1`
y `--filter=blob:none`: git.kernel.org no soporta `--filter`. El CD publica con el kernel completo.

**El CD** (`.github/workflows/cd.yml`): publicar es subir `VERSION` en un PR. **Corre sólo cuando un push a `main`
cambia `VERSION`**, no en los PR ni en los merges que no la tocan. Si esa versión no tiene tag:
1. `extraer`: el kernel fijado completo (el submódulo `linux`, shallow), `meson compile` (el IR y el crate) y
   `meson test`, en la misma imagen del CI; el crate se verifica con `cargo publish --dry-run`.
2. `publicar`, con la aprobación del environment `release` (William): el crate a **crates.io** y después el tag
   `vX.Y.Z` y la GitHub Release con `UAPI.merged.json` y `SHA256SUMS`. `X.Y.Z-rc.N` sale como pre-release (William:
   "el primer release es con v0.1.0-rc con release candidate").

crates.io con **Trusted Publishing** (OIDC, `rust-lang/crates-io-auth-action`): un token temporal por publicación. La
primera publicación de un crate nuevo no puede usarlo: para esa, el secreto `CARGO_REGISTRY_TOKEN` del environment
`release`; si existe se usa, si no, OIDC. A mano (`workflow_dispatch`) el CD extrae y genera en cualquier rama, sin
publicar.

**El IR publicado lo produce sólo el CI** (LLVM 19 de Debian). Medido el 2026-12-02 contra el IR de Fedora con clang
23: los valores, tamaños y offsets son idénticos; cambian `extractor.libclang`, cómo escribe clang el nombre (`c`) de 22
campos de tipos anónimos y de un parámetro de `landlock_add_rule` (`const`), y `manifest.path`, que es relativo al
builddir.

Los secretos los vigila el secret scanning de GitHub. Las actions van fijadas por SHA; Dependabot
(`.github/dependabot.yml`) propone las actualizaciones de las actions y de Cargo.

## Convenciones

- Docs en español, con el porqué; código e identificadores en inglés.
- Los docs distinguen lo **medido** (con fuente o comando) de la **inferencia** (marcada como tal).
- Nada entra sin test. Sin justfile: cada cosa con su herramienta (Meson, Cargo).
- Nunca `git commit -a` ni `git add -A`: rutas explícitas. Nunca `push --force`.
