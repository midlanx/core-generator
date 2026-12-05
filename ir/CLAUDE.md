# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

# core-generator/ir: el generador del IR

**El primer paso del pipeline** (el repo y el pipeline entero: `../CLAUDE.md`). Lee el kernel de Linux fijado con
libclang y escribe el **IR** (`UAPI.merged.json`): un JSON versionado con lo que piden los manifiestos (syscalls,
ioctls, constantes y structs), cada ítem con la feature que lo pide (`gate`) y la versión del kernel desde la que existe
(`desde`). El segundo paso, el generador de la UAPI (`../uapi`), lo lee y escribe el crate `midland-uapi`.

Lo decidió William el 2026-12-02 ("no veo descabellada la idea de que el generador sea un repo aparte.. vamos ha
hacerlo asi"):
- **Sólo se procesa lo que piden los manifiestos** ("LO QUE NO PIDE MIDLAND NO SE PROCESA"). El IR no es la UAPI
  entera: es lo que necesita la plataforma.
- **El kernel y los manifiestos viven acá**, porque deciden qué se extrae. Pedir algo nuevo del kernel es un PR que
  lo agrega al manifiesto base o al de una feature (audio, senales, wayland…).
- **Los backends no necesitan el kernel:** leen sólo el IR. El primero, el de Rust, vivió en el repo core-uapi y desde
  el 2026-12-03 está en `../uapi` (William: son pasos del mismo pipeline, una sola versión). Otro lenguaje (Swift,
  C23, Python) sería otro backend que consume el mismo IR.
- **La disponibilidad por versión del kernel** (el @available) sale de acá, incremental: cuando sale una versión
  nueva se procesa sólo esa, y cuando un manifiesto pide un ítem nuevo se calcula sólo ese ítem. Cómo quedó
  (`src/since`, 2026-12-03): lo incremental es la bajada (el clon de la historia guarda lo que ya bajó; una versión
  nueva baja sólo su commit y sus blobs nuevos); el cálculo se rehace entero, porque con la historia ya bajada todos
  los ítems tardan 1,9 s (medido): una caché por ítem no ahorraría nada que se note. El IR entero, en cambio, no se
  vuelve a extraer si sus entradas no cambiaron (el hash de sus entradas en `.github/workflows/ir.yml`: ver `../CLAUDE.md`).

## Qué hay

Llegó desde core/uapi el 2026-12-02 con la historia de sus archivos (`git filter-repo`, desde INIT); los nombres
nuevos se aplicaron a toda la historia (William: "mudar los nombres ya"). El 2026-12-03 pasó de la raíz del repo a
`ir/` con `git mv` (la historia de cada archivo sigue: `git log --follow`).

**Un solo generador, ordenado por dominio y no por lenguaje** (William, 2026-12-02: "me sirve mas ver por dominio que
por lenguaje"). Un proyecto Meson en `ir/` con C23 y Rust:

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
  piden los manifiestos (lo que está en el IR). Reemplaza a `disponibilidad.tsv` de core-uapi. `smoke.manifest`
  (openat, close, read, write) es el de `-Dsmoke=true`: una extracción de punta a punta rápida en local; el CI ya no
  lo usa (ver `../CLAUDE.md`, el CI).
- `kernel/`: kbuild (`kernel/meson.build`), `kernel/kernel.config` (allyesconfig con `kernel.config` encima, fuera
  del árbol, `LLVM=1`) y `kernel/sparse-checkout.sh` (los patrones del kernel en sparse).
- `linux`: el submódulo del kernel fijado (`update = none`), en `ir/linux`.
- `extraer.sh`: la extracción que se publica (todos los manifiestos, con `desde`, y sus pruebas), en `build/`. La
  corren el CI y el CD; sus opciones son parte de las entradas del IR.
- `.clang-format`, `.clang-tidy` y sus `-include`: acá y no en la raíz, porque Meson los busca en la raíz del proyecto
  (`ir/`) y sólo hay C acá.
- De la raíz del repo, compartido con `../uapi`: la versión (`../VERSION`, el `version` del proyecto Meson), el
  toolchain de Rust (`../rust-toolchain.toml`) y el workspace de Cargo (`../Cargo.toml`, con un solo `Cargo.lock`:
  Meson compila sólo `-p midland-ir-merge -p midland-ir-since`).

## Comandos

Desde `ir/` (los de cargo, desde cualquier lado del repo):

```bash
git -C .. submodule update --init --checkout --depth 1 ir/linux   # el kernel fijado (update = none)
CC=clang meson setup build                               # una vez
meson compile -C build                                   # el IR: build/UAPI.merged.json
CC=clang ./extraer.sh                                    # lo mismo que el CI y el CD: todo, con `desde`, y las pruebas
meson test -C build                                      # todas las pruebas
meson test -C build --suite extract-unit                 # las pruebas unit de src/extract (sin el kernel)
meson test -C build --suite extract-integracion          # libclang sobre C escrito en la prueba
meson test -C build 'unit cexpr' --print-errorlogs       # una sola prueba (nombres: 'unit <x>', 'integracion libclang'…)
ninja -C build clang-format-check                        # formato (clang-format; `clang-format` lo aplica)
ninja -C build clang-tidy                                # lint (`clang-tidy-fix` aplica los arreglos)
cargo fmt --check -p midland-ir-merge -p midland-ir-since
cargo clippy -p midland-ir-merge -p midland-ir-since --all-targets --locked -- -D warnings
cargo test -p midland-ir-merge -p midland-ir-since --locked
CC=clang meson setup build -Ddisponibilidad=disabled     # el IR sin `desde`, sin red
```

El builddir del IR que se publica es `ir/build` a propósito: el IR guarda la ruta de cada manifiesto relativa al
builddir (`manifest.path`: `../manifest/base.manifest`), así que con otro builddir el IR cambia.

Sin el kernel (`-Dextraer=disabled`) sólo se compilan src/extract, src/merge, src/since y las pruebas: es lo que hacen
los jobs de lint y pruebas del CI. Con el kernel, la disponibilidad (`-Ddisponibilidad`, auto: siempre que se extrae)
pide red: baja la historia del kernel del espejo de GitHub a `build/linux-historia` (ver abajo). cargo corre con
`-C /` desde Meson, para no ver el `[patch]` del árbol `~/midland2`. El proyecto compila por omisión con `-Werror`,
ASan y UBSan (`meson.build`); la cobertura del CI usa otro builddir con `-Db_sanitize=none`.

## Cómo fluye el IR

`meson.build` arma la cadena completa (sólo con `extraer` activo):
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
10.109 blobs, ~89 MiB y 13–23 s; con el clon ya bajado, 1,9 s y nada de red. La extracción del CI la calcula siempre
(`extraer.sh`: `-Ddisponibilidad=enabled`).

Formato del manifiesto (una directiva por línea, `#` comenta): `src` (.c con syscalls), `syscall` (nombre o patrón con
`*`), `tu` (.c que aporta las banderas para leer los headers), `header` (sus `#define` enteros, ioctls y
structs/unions), `exclude` (patrón). **Una feature nueva** es `manifest/features/<x>.manifest` **más** agregarla a la
lista `features` de `meson.build` **más** una línea en `[features]` de `../uapi/midland-uapi/Cargo.toml` (el generador
de la UAPI falla si no coinciden). Los comentarios de los manifiestos todavía nombran `just uapi-ui`, `extractor/` y
core/uapi: son de antes de la mudanza. Cualquier cambio de un manifiesto (aunque sea un comentario) cambia su sha256,
que va en el IR: el IR se vuelve a extraer.

En src/extract, lo que se pueda probar sin libclang va en `extract-puro` con su prueba `unit_<x>.c` (TAP, sin
archivos ni procesos); los adaptadores sólo traducen cursores de libclang a esa parte pura y se prueban en
`integ_libclang.c` con C escrito en memoria. Las pruebas nuevas se registran en `src/extract/tests/meson.build`.

## El kernel en sparse

`kernel/sparse-checkout.sh` y `../.github/actions/kernel-sparse`: medido el 2026-12-02 con strace, la extracción abre
4.358 archivos del kernel (29 MB de 1,6 GB): los `Kconfig`/`Makefile`/`Kbuild` de todo el árbol (allyesconfig los lee
todos), `include/`, `arch/x86/`, `scripts/`, lo de kbuild en `tools/`, y los `.c` de los manifiestos con sus headers.
Los patrones cubren eso con margen por carpeta (~15.400 archivos con todos los manifiestos) y el IR sale idéntico byte
a byte al del kernel completo (medido otra vez el 2026-12-02, y el 2026-12-03 con el kernel en `ir/linux`: el IR del
sparse en la imagen del CI es byte a byte el de la Release v0.1.0-rc.1). `kernel/sparse-checkout.sh MANIFIESTO...` arma
los patrones para los manifiestos que se le pasan, más lo que `prepare` de kbuild compila siempre (`kernel/bounds.c`,
`kernel/time/timeconst.bc`, `kernel/sched/`): el smoke los necesita porque sus manifiestos no traen esas carpetas. Se
baja el mismo commit del espejo de GitHub (`torvalds/linux`), con `--depth 1` y `--filter=blob:none`: git.kernel.org no
soporta `--filter`. El fetch y el checkout (que baja los blobs) muestran su progreso, tienen tiempo límite y se
reintentan (una vez el fetch se colgó 208 s en GitHub sin mostrar nada).

**El IR publicado lo produce sólo el CI.** Medido el 2026-12-02: el IR del CI (LLVM 23.1.8, apt.llvm.org) y el de la
máquina de William (LLVM 23.1.6, Fedora) son iguales salvo `extractor.libclang` y `manifest.path` (relativo al
builddir). Medido otra vez el 2026-12-03 con `ir/extraer.sh` en local: sólo `extractor.libclang` (4 líneas); con el
builddir en `ir/build`, `manifest.path` es el mismo. Con LLVM 19 en el CI, además cambiaba cómo escribe clang el nombre
(`c`) de 22 campos de tipos anónimos y de un parámetro de `landlock_add_rule`: por eso el CI y local van con la misma
versión mayor, y por eso la versión de libclang es una de las entradas del IR.

**clang-tidy 23** trajo cuatro chequeos nuevos que quedan activos como avisos, sin frenar el CI, porque pueden ser
pistas de comportamiento indefinido (William: "dejelos warnings no los quite"). El análisis de cada caso está en
`.clang-tidy`; entre ellos hay un posible error real en `cval_norm` (`cexpr.c:21-23`: nada impide `size <= 0`).
