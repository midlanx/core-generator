# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# midland2/core/generator

**El generador de la UAPI de Midland.** Lee el kernel de Linux fijado con libclang y publica el **IR**: un JSON
versionado con lo que piden los manifiestos (syscalls, ioctls, constantes y structs), cada ítem con la feature que lo
pide (`gate`) y la versión del kernel desde la que existe.

Lo decidió William el 2026-12-02 ("no veo descabellada la idea de que el generador sea un repo aparte.. vamos ha
hacerlo asi"):
- **Sólo se procesa lo que piden los manifiestos** ("LO QUE NO PIDE MIDLAND NO SE PROCESA"). El IR no es la UAPI
  entera: es lo que necesita la plataforma.
- **El kernel y los manifiestos viven acá**, porque deciden qué se extrae. Pedir algo nuevo del kernel es un MR a
  este repo: se agrega al manifiesto base o al de una feature (audio, senales, wayland…).
- **Los backends viven en repos aparte y no necesitan el kernel.** El primero es
  [core-uapi](https://github.com/midlanx/core-uapi): IR → crate Rust `midland-uapi`, con `quote` y `prettyplease`.
  Otro lenguaje (Swift, C23, Python) sería otro repo que consume el mismo IR.
- **La disponibilidad por versión del kernel** (el @available) sale de acá, incremental: cuando sale una versión
  nueva se procesa sólo esa, y cuando un manifiesto pide un ítem nuevo se calcula sólo ese ítem. Cómo quedó
  (`src/since`, 2026-12-03): lo incremental es la bajada (el clon de la historia guarda lo que ya bajó; una versión
  nueva baja sólo su commit y sus blobs nuevos); el cálculo se rehace entero, porque con la historia ya bajada todos
  los ítems tardan 1,9 s (medido): una caché por ítem no ahorraría nada que se note.

## Qué hay

Llegó desde core/uapi el 2026-12-02 con la historia de sus archivos (`git filter-repo`, desde INIT); los nombres
nuevos se aplicaron a toda la historia (William: "mudar los nombres ya").

**Un solo generador, ordenado por dominio y no por lenguaje** (William, 2026-12-02: "me sirve mas ver por dominio que
por lenguaje"). Un proyecto Meson en la raíz con C23 y Rust:

- `src/extract/`: C23 con libclang (antes `frontend/`, y antes `extractor/`). Lee los `.c` del kernel que nombran los
  manifiestos con las banderas reales de kbuild y emite un IR por manifiesto. El binario es `midland-c-ir`. La lógica
  pura (evaluador de macros, ioctls, modelo del análisis, manifiesto, tabla de syscalls, JSON) está en la biblioteca
  `extract-puro`, sin libclang; los adaptadores de libclang, en `extract-adaptador`. Pruebas en `src/extract/tests/`.
- `src/merge/`: Rust. `midland-ir-merge` junta la base y las features en un solo IR, cada ítem con su `gate`.
- `src/since/`: Rust. `midland-ir-since` le agrega al IR juntado desde qué versión del kernel existe cada syscall,
  constante e ioctl (`desde`): es `UAPI.merged.json`, lo que se publica. La parte pura (versiones y tags, la tabla de
  syscalls, las definiciones de un header como texto, el método, el IR) se prueba sin red ni kernel; el adaptador de
  git (`git.rs`), con un repo local (`file://`) en la prueba de punta a punta de `main.rs`.
- `manifest/`: `base.manifest` y una feature por manifiesto en `features/` (audio, senales, wayland). **La
  disponibilidad por versión del kernel no es una tabla escrita a mano:** la calcula src/since, sólo para lo que
  piden los manifiestos (lo que está en el IR). Reemplaza a `disponibilidad.tsv` de core-uapi.
- `kernel/`: kbuild (`kernel/meson.build`) y `kernel/kernel.config` (allyesconfig con `kernel.config` encima, fuera
  del árbol, `LLVM=1`).
- `linux`: el submódulo del kernel fijado (`update = none`).
- **Lo de Vulkan no está acá:** quedó en core/uapi, sin tocar (William: "vulkan aun no se toca queda roto").

## Comandos

```bash
git submodule update --init --checkout --depth 1 linux   # el kernel fijado (el submódulo tiene update = none)
CC=clang meson setup build                               # una vez
meson compile -C build                                   # el IR: build/UAPI.merged.json
meson test -C build                                      # todas las pruebas
meson test -C build --suite extract-unit                 # las pruebas unit de src/extract (sin el kernel)
meson test -C build --suite extract-integracion          # libclang sobre C escrito en la prueba
meson test -C build 'unit cexpr' --print-errorlogs       # una sola prueba (nombres: 'unit <x>', 'integracion libclang'…)
ninja -C build clang-format-check                        # formato (clang-format; `clang-format` lo aplica)
ninja -C build clang-tidy                                # lint (`clang-tidy-fix` aplica los arreglos)
cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked   # src/merge, src/since
CC=clang meson setup build -Ddisponibilidad=disabled     # el IR sin `desde`, sin red
```

Sin el kernel (`-Dextraer=disabled`) sólo se compilan src/extract, src/merge, src/since y las pruebas: es lo que hace
el CI. Con el kernel, la disponibilidad (`-Ddisponibilidad`, auto: siempre que se extrae) pide red: baja la historia
del kernel del espejo de GitHub a `build/linux-historia` (ver abajo). cargo
corre con `-C /` desde Meson, para no ver el `[patch]` del árbol `~/midland2`. El proyecto compila por omisión con
`-Werror`, ASan y UBSan (`meson.build` de la raíz); la cobertura del CI usa otro builddir con `-Db_sanitize=none`.

## Cómo fluye el IR

El `meson.build` de la raíz arma la cadena completa (sólo con `extraer` activo):
1. Lee las líneas `src`/`tu` de todos los manifiestos y le pide a kbuild (`kernel/meson.build`) que compile sólo esos
   `.o`, fuera del árbol en `build/kernel`, para tener sus banderas reales en `compile_commands.json` y la tabla de
   syscalls.
2. `midland-c-ir` corre una vez por manifiesto (`build/UAPI.json`, `build/UAPI-<feature>.json`). Si falta un ancla, falla
   con mensaje: nunca emite menos en silencio; las fuentes que no aportan nada quedan registradas en el IR.
3. `midland-ir-merge` junta todo en `build/UAPI.sin-desde.json`: la base primero y en su orden (`gate` vacío), después
   lo de cada feature; si la base y una feature piden el mismo ítem, tiene que ser idéntico. Los tipos anónimos se
   identifican por su estructura (`anon_<feature>_<n>` si la base no tiene uno igual). El schema es `midland-uapi/1`.
4. `midland-ir-since` le agrega la disponibilidad y escribe `build/UAPI.merged.json`, lo que se publica. Con
   `-Ddisponibilidad=disabled` no corre y el paso 3 escribe directo `build/UAPI.merged.json`, sin `desde`.

**La disponibilidad en el IR** (el contrato que leen los backends; agregarla no cambió el schema: son campos nuevos):
- `desde` en cada objeto de `syscalls`, `constants` e `ioctls` que entró al kernel **después del piso**: un string
  `"MAYOR.MENOR"` (`"4.3"`, `"6.13"`), la primera versión de Linux que lo tiene. Se compara por número (4.9 < 4.10),
  no como texto. **Sin `desde`, el ítem ya estaba en el piso**: Midland soporta Linux desde la v4.0 (William,
  2026-12-02). Si el ítem es nuevo en el kernel fijado (un -rc), `desde` es la versión del fijado (hoy `"7.2"`).
- `disponibilidad` en la raíz: `{"piso": "4.0", "versiones": ["4.0", "4.1", …, "7.1", "7.2"]}`, las versiones que se
  leyeron (los releases del piso al fijado, y el fijado al final). Todo `desde` es una de ellas.
- Los tipos (`types`) no llevan `desde`: un struct puede crecer entre versiones (clone_args, sched_attr) y un
  `desde` no diría qué tamaño entiende cada kernel.
- Para una syscall con `desde`, el `sondeo` (del manifiesto) es cómo probarla en tiempo de ejecución. src/since avisa
  (sin fallar) de las syscalls con `desde` y sin `sondeo`: hoy `mlock2` (4.4), `pkey_free` (4.9) y
  `landlock_add_rule` (5.13).

**Cómo se calcula** (`src/since/since.rs`): una foto por release `vX.Y` del piso al fijado (sin los -rc) más el
commit fijado (el `kernel.rev` del IR; su versión sale de su Makefile). Un ítem existe en una foto si:
- syscall: está en `syscall_64.tbl` de x86_64 (abi `common` o `64`; antes de v4.2 estaba en `arch/x86/syscalls/`);
- constante o ioctl: su header (el `header` del IR) tiene un `#define` o un enumerador con ese nombre, o lo tiene otro
  header de la UAPI (`include/uapi`, `arch/x86/include/uapi`) con el mismo cuerpo que en la foto siguiente: se movió
  de header (input-event-codes.h salió de input.h en v4.4; SA_RESTART pasó de asm/signal.h a asm-generic/signal-defs.h en v5.11).
`desde` es la primera foto de la racha que termina en el fijado. Si la racha no llega al piso, pero en el piso el
ítem estaba con el mismo cuerpo en cualquier header de `include/` o `arch/x86/include/` (no sólo la UAPI), también
existía: sólo pasó a la UAPI después (TFD_* de include/linux/timerfd.h en v4.10, EFD_* de include/linux/eventfd.h en
v6.5). Un header interno sólo cuenta en el piso: PKEY_DISABLE_ACCESS estuvo en include/linux/pkeys.h desde v4.6, pero
userspace no lo podía usar hasta las syscalls de v4.9. Las definiciones se leen como texto (`cdefs.rs`: sin
comentarios, sin evaluar `#if`), así que comparar cuerpos es conservador: un cambio de forma (`1` → `0x1`) en el
momento de la mudanza da un `desde` más nuevo, nunca uno más viejo. Si el kernel fijado no define un ítem en el header
que dice el IR, falla: el texto y libclang no coinciden.

Es el método de la tabla a mano que reemplaza (`disponibilidad.tsv` de core-uapi: syscall_64.tbl de cada release, los
headers de la UAPI de cada release, corregido contra el árbol completo de v4.0): medido el 2026-12-03, los 83 ítems
de la tabla (14 syscalls y 69 ítems) dan lo mismo. Con todos los manifiestos, llevan `desde` 17 de 73 syscalls, 1377
de 3626 constantes y 93 de 310 ioctls.

**La historia del kernel** (`src/since/git.rs`): un clon del espejo de GitHub (`torvalds/linux`; git.kernel.org no
soporta `--filter`) en `build/linux-historia`, con un commit por versión (`--depth 1`) y `--filter=blob:none`; de los
blobs baja sólo los que lee (los headers de la UAPI de cada versión, la tabla de syscalls y los headers enteros del
piso), en un solo pedido. git corre con `GIT_NO_LAZY_FETCH=1`: pedir de a un blob tarda minutos, así que si faltara
uno falla en lugar de bajarlo en silencio. Medido el 2026-12-03 en la máquina de William: desde cero, 64 commits y
10.109 blobs, ~89 MiB y 13–23 s; con el clon ya bajado, 1,9 s y nada de red. El smoke del CI también la calcula
(cuesta lo mismo, no depende de cuántos ítems haya): es la única prueba en un PR de que src/since habla con el espejo.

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
- `main` protegida: todo entra por PR con el CI en verde; nadie hace push directo ni force push.
- Una rama por cambio, desde `main`, y un PR. Lo que entra a `main` es publicable.
- La versión tiene una sola fuente: `VERSION`, `X.Y.Z` o `X.Y.Z-rc.N` para un release candidate.

**El CI** (`.github/workflows/ci.yml`) corre **sólo en los PR**: el ruleset de `main` exige la rama al día con `main`,
así que el PR prueba exactamente lo que queda en `main` y el merge no lo repite. Sin el kernel (`-Dextraer=disabled`),
salvo `smoke-extraer`. Corre en la imagen `rust:1.98.1-slim-trixie`, con **LLVM 23 de apt.llvm.org**
(`.github/actions/llvm`; William, 2026-12-02: "usemos la 23"): la misma versión mayor que la máquina de William
(Fedora, LLVM 23), así que clang-format, clang-tidy y el IR dan lo mismo en local y en el CI. apt.llvm.org guarda sólo
el último build de la 23 (23.1.x): un arreglo nuevo entra solo. Jobs:
- `merge-fmt-clippy-test`: `cargo fmt --check`, `cargo clippy -D warnings` y `cargo test` del Rust (src/merge y
  src/since; el nombre es de antes de src/since). Instala git: la prueba de punta a punta de src/since arma un repo
  local;
- `extract-formato` (clang-format-check), `extract-lint` (clang-tidy), `extract-pruebas` (las suites `extract-unit`
  y `extract-integracion`, con el JUnit como artifact) y `extract-cobertura` (llvm-cov: el reporte en el resumen
  del job y el lcov como artifact);
- `cargo-deny-sin-libc`: ninguna libc en el código de Rust, ni transitiva (`deny.toml`);
- `version` (en el PR, aviso): `VERSION` con formato válido, y si su tag ya existe.
- `smoke-extraer`: la extracción de punta a punta con lo mínimo (William, 2026-12-02: "el smoke test es el de CD y
  necesitamos algo mas simple para el smoke test solo generar base y solo unos cuantos syscalls"):
  `meson setup -Dsmoke=true` extrae `manifest/smoke.manifest` (openat, close, read, write) como base, con la feature
  wayland para que el merge también corra, y el kernel en sparse sólo para esos manifiestos. Medido el 2026-12-02 en la
  máquina de William: la extracción del smoke tarda 14 s, la completa 58 s. Calcula también la disponibilidad
  (`-Ddisponibilidad=enabled`): ninguna de sus syscalls tiene `desde`, pero es lo único en un PR que prueba src/since
  contra el espejo de GitHub. Medido el 2026-12-03 en local: el smoke entero (`meson compile` desde cero) 30 s, de los
  que 13 s son la disponibilidad (la historia se baja entera aunque haya pocos ítems). Sólo si el cambio toca lo que cambia el IR
  (lo decide el job `cambios`: `manifest/`, `src/`, `kernel/`, el kernel fijado, el build); un PR de docs no baja el
  kernel. El IR del smoke queda como artifact (`ir-smoke`); no se publica.

**El kernel en sparse** (`kernel/sparse-checkout.sh` y `.github/actions/kernel-sparse`): medido el 2026-12-02 con
strace, la extracción abre 4.358 archivos del kernel (29 MB de 1,6 GB): los `Kconfig`/`Makefile`/`Kbuild` de todo el
árbol (allyesconfig los lee todos), `include/`, `arch/x86/`, `scripts/`, lo de kbuild en `tools/`, y los `.c` de los
manifiestos con sus headers. Los patrones cubren eso con margen por carpeta (~15.400 archivos con todos los
manifiestos) y el IR sale idéntico byte a byte al del kernel completo (medido otra vez el 2026-12-02 con los patrones
actuales). `kernel/sparse-checkout.sh MANIFIESTO...` arma los patrones para los manifiestos que se le pasan, más lo
que `prepare` de kbuild compila siempre (`kernel/bounds.c`, `kernel/time/timeconst.bc`, `kernel/sched/`): el smoke
los necesita porque sus manifiestos no traen esas carpetas. Se baja el mismo commit del espejo de GitHub
(`torvalds/linux`), con `--depth 1` y `--filter=blob:none`: git.kernel.org no soporta `--filter`.

**El CD** (`.github/workflows/cd.yml`): publicar es subir `VERSION` en un PR. En un push a `main` que cambia `VERSION`
a una versión sin tag, extrae del kernel fijado en sparse, con todos los manifiestos, con
`meson setup build -Dextraer=enabled -Ddisponibilidad=enabled` (el IR publicado trae siempre `desde`),
`meson compile` y `meson test`, en la misma imagen del CI, y espera la aprobación del environment `release` (William).
Con la aprobación crea el tag `vX.Y.Z` y la GitHub Release con `UAPI.merged.json` y `SHA256SUMS`; `X.Y.Z-rc.N` sale
como pre-release (William: "el primer release es con v0.1.0-rc con release candidate"). **El CD corre sólo cuando un
push a `main` cambia `VERSION`**: no en los PR ni en los merges que no la tocan. A mano (`workflow_dispatch`) extrae
en cualquier rama y deja el IR como artifact, sin publicar.

**El IR publicado lo produce sólo el CI.** Medido el 2026-12-02: el IR del CI (LLVM 23.1.8, apt.llvm.org) y el de la
máquina de William (LLVM 23.1.6, Fedora) son iguales salvo `extractor.libclang` y `manifest.path` (relativo al
builddir). Con LLVM 19 en el CI, además cambiaba cómo escribe clang el nombre (`c`) de 22 campos de tipos anónimos y
de un parámetro de `landlock_add_rule`: por eso el CI y local van con la misma versión mayor.

**clang-tidy 23** trajo cuatro chequeos nuevos que quedan activos como avisos, sin frenar el CI, porque pueden ser
pistas de comportamiento indefinido (William: "dejelos warnings no los quite"). El análisis de cada caso está en
`.clang-tidy`; entre ellos hay un posible error real en `cval_norm` (`cexpr.c:21-23`: nada impide `size <= 0`).

Los secretos los vigila el secret scanning de GitHub. Las actions van fijadas por SHA; Dependabot
(`.github/dependabot.yml`) propone las actualizaciones de las actions y de Cargo.

## Convenciones

- Docs y commits en español, con el porqué; código e identificadores en inglés.
- Los docs distinguen lo **medido** (con fuente o comando) de la **inferencia** (marcada como tal).
- Nada entra sin test. Sin justfile: cada cosa con su herramienta (Meson, Cargo).
- Nunca `git commit -a` ni `git add -A`: rutas explícitas. Nunca `push --force`.
