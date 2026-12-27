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
- `src/oracle/`: Rust. `midland-ir-oracle` compara el IR con los headers de la UAPI en C (`UAPI.headers.tar.zst`) con
  clang. Ver "El oráculo", abajo.
- `manifest/`: `base.manifest` y una feature por manifiesto en `features/` (audio, senales, wayland). **La
  disponibilidad por versión del kernel no es una tabla escrita a mano:** la calcula src/since, sólo para lo que
  piden los manifiestos (lo que está en el IR). Reemplaza a `disponibilidad.tsv` de core-uapi. `smoke.manifest`
  (openat, close, read, write) es el de `-Dsmoke=true`: una extracción de punta a punta rápida en local; el CI ya no
  lo usa (ver `../CLAUDE.md`, el CI).
- `kernel/`: kbuild (`kernel/meson.build`), `kernel/kernel.config` (allyesconfig con `kernel.config` encima, fuera
  del árbol, `LLVM=1`), `kernel/sparse-checkout.sh` (los patrones del kernel en sparse), `kernel/headers-install.sh` (`make
  headers_install` de cero) y `kernel/headers-tar.sh` (los headers instalados en el tarball reproducible
  `UAPI.headers.tar.zst`; lo prueba `kernel/test-headers-tar.sh`).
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
meson test -C build --suite oraculo --print-errorlogs    # el IR contra los headers de la UAPI en C (con el kernel)
meson test -C build --suite tarball --print-errorlogs    # el tarball de headers: su listado y su sha256 reproducido
meson test -C build ir-de-release --print-errorlogs      # ../.github/scripts/ir-de-release.sh con un curl de mentira (sin red)
cargo fmt --check -p midland-ir-merge -p midland-ir-oracle -p midland-ir-since
cargo clippy -p midland-ir-merge -p midland-ir-oracle -p midland-ir-since --all-targets --locked -- -D warnings
cargo test -p midland-ir-merge -p midland-ir-oracle -p midland-ir-since --locked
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
5. Los headers de la UAPI en C: `kernel/meson.build` los instala con `make headers_install` (`build/kernel/headers/`) y
   `kernel/headers-tar.sh` los empaca en `build/kernel/UAPI.headers.tar.zst`, lo que se publica al lado del IR. Y
   `midland-ir-oracle` compara el IR con ellos (las pruebas `oraculo`, en `meson test`).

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
de la tabla (14 syscalls y 69 ítems) dan lo mismo. Con todos los manifiestos, llevan `desde` 17 de 80 syscalls, 1377
de 3641 constantes y 93 de 310 ioctls (medido el 2026-12-21).

**La historia del kernel** (`src/since/git.rs`): un clon del espejo de GitHub (`torvalds/linux`; git.kernel.org no
soporta `--filter`) en `build/linux-historia`, con un commit por versión (`--depth 1`) y `--filter=blob:none`; de los
blobs baja sólo los que lee (los headers de la UAPI de cada versión, la tabla de syscalls y los headers enteros del
piso), en un solo pedido. git corre con `GIT_NO_LAZY_FETCH=1`: pedir de a un blob tarda minutos, así que si faltara
uno falla en lugar de bajarlo en silencio. Medido el 2026-12-03 en la máquina de William: desde cero, 64 commits y
10.109 blobs, ~89 MiB y 13–23 s; con el clon ya bajado, 1,9 s y nada de red. La extracción del CI la calcula siempre
(`extraer.sh`: `-Ddisponibilidad=enabled`).

**Lo que pide libmidland-c** (2026-12-21): `tgkill`, `sched_getparam`, `sched_setscheduler`, `sched_getscheduler`, `fork`,
`clock_getres` y `poll` (en `fs/select.c`, un `src` nuevo; la carpeta `fs/` ya estaba en el sparse) y `asm-generic/poll.h`
(`POLL*` y `struct pollfd`; `asm/poll.h` de x86 es sólo su envoltorio). El IR pasó de 73 a 80 syscalls, de 3.626 a 3.641
constantes (15 `POLL*`: `POLLFREE` y `POLL_BUSY_LOOP` son `(__force __poll_t)…`, internos del kernel, pero el header
instalado los deja) y a 336 tipos. **`_NSIG` y `NSIG` no son UAPI de x86_64** y no se piden: `_NSIG` (64) está en
`asm-generic/signal.h`, que el `asm/signal.h` de x86 no incluye, y en el header interno `arch/x86/include/asm/signal.h`;
`NSIG` vale 32 bajo `#ifndef __KERNEL__` (el número viejo, sin las señales de tiempo real).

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

## Los headers de la UAPI en C y el oráculo

**Una sola UAPI** (William, 2026-12-21; ver `../CLAUDE.md`): C y Rust ven el mismo kernel fijado. La UAPI en C no sale
del IR: es `make headers_install` del mismo kernel y el mismo commit, y el IR se **verifica** contra ella.

**El tarball** (`kernel/headers-tar.sh`, `UAPI.headers.tar.zst`, con `include/` adentro: `asm`, `asm-generic`, `linux`,
`drm`, `sound`…). Reproducible: `tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime=@<fecha del
commit del kernel> --mode=u=rwX,g=rX,o=rX`, y `zstd -19 -T1`. Se arma en `meson compile` (la extracción): el target
`kernel-headers` corre `kernel/headers-install.sh`, que **borra `headers/` antes** de `make headers_install` (usa rsync sin
`--delete`: un header que el kernel nuevo ya no tiene quedaría del kernel anterior) y depende del `HEAD` del kernel fijado
(`depend_files`: cambiar `ir/linux` lo reinstala, y con él el tarball). Medido el
2026-12-21 (kernel 3dab139d, zstd 1.6.0 de Fedora): 1025 archivos, 1,5 MB, sha256 `16c55ffd…944eb8e`;
- dos construcciones (borrando `headers/` y el tarball entre medio) dan el mismo sha256;
- armado con `umask 077`, con todos los archivos con otra fecha (`touch -d 2001-01-01`) y con los permisos cambiados: el
  mismo sha256;
- armado desde un kernel en sparse (los patrones de `sparse-checkout.sh` con todos los manifiestos, ~15.380 archivos,
  checkout del mismo commit): el mismo sha256, así que los patrones alcanzan para `headers_install`;
- `diff -rq` de cada carpeta (`asm`, `asm-generic`, `cxl`, `drm`, `fwctl`, `linux`, `misc`, `mtd`, `rdma`, `regulator`,
  `scsi`, `sound`, `video`, `xen`) contra `libc/build/sysroot/include` (lo que instaló la libc): 0 diferencias.
La prueba `tarball de headers` (suite `tarball`, `kernel/test-headers-tar.sh`) hace en cada `meson test`: (1) `tar -t` del
tarball tiene que listar exactamente el árbol instalado (`find include`): ni un header de más ni de menos; (2) rearmar el
tarball con `headers-tar.sh` en un directorio temporal tiene que dar el mismo sha256. Medido que falla con un header de más
en el árbol (`include/linux/viejo.h`), con uno de menos (`futex.h` movido) y con otra compresión (`zstd -1`, mismo
listado), y que pasa con el árbol y el tarball de verdad (1078 entradas, sha256 `16c55ffd…944eb8e`). Medido también que
`headers-install.sh` sobre un destino con un header viejo lo borra (el árbol queda igual al de `build/kernel/headers`).
Los mismos bytes dependen de la versión de zstd (la de Debian en el CI puede no ser la de Fedora): por eso `zstd` es una
entrada de `UAPI.inputs`. [INFERENCIA] Con otro zstd el sha256 del CI sería otro; el contenido, el mismo. No está medido
en el CI.

**El oráculo** (`src/oracle`, binario `midland-ir-oracle`; modelo: `../uapi/src/bin/vk_oracle.rs`, el de Vulkan). Lee
`UAPI.merged.json` y escribe un TU de C con una `static_assert` por línea, y lo compila con `clang -fsyntax-only
-nostdlibinc -isystem <headers>/include` (`--target=x86_64-unknown-linux-gnu`). Cada aserción lleva en su mensaje el id
del ítem; los errores de clang se atribuyen a un ítem por el número de línea. Qué compara:
- **constante:** el valor (con el signo y el ancho del IR: `unsigned long long` o `long long`, incluidos los negativos);
  si es un `#define` y el modo es C23, también `sizeof` y el signo. Un enumerador (593; el IR lo escribe con su propio
  nombre en `c`) sólo por valor: su tipo es el del enum en el IR, `int` en C23 y el enum en C++. En C++ tampoco el tipo
  de los `#define`: una constante de carácter (`'b'`: ELFMAG1, DRM_IOCTL_BASE, DMA_BUF_BASE, SYNC_IOC_MAGIC…, 8) es `char`.
- **ioctl:** el valor, armado con la codificación de x86_64 (`dir<<30 | size<<16 | tipo<<8 | nr`). Los 13 con parámetros
  (`EVIOCGNAME(len)`, `EVIOCGBIT(ev, len)`) se llaman con valores impares y distintos por parámetro, por su posición en
  `params` (5, 7, 9…): `EVIOCGBIT(5, 7)`. Así una expresión del IR que confunda `ev` con `len` no pasa por casualidad.
- **syscall:** `__NR_x == nr` (`asm/unistd.h`).
- **tipo UAPI con nombre:** `sizeof` y `__alignof__` del tipo, y de cada campo que no es un bitfield `__builtin_offsetof`,
  `sizeof(((T*)0)->campo)` y, si es un entero (no un enum), el signo (`(__typeof__(((T*)0)->campo))-1 < 0`, que vale en C23
  y en C++). Se nombra con el `c` del IR (`struct x`, o el typedef: los 6 `Elf32_Dyn`… no necesitan excepción). Un arreglo
  flexible (`T[]`) compara el `sizeof` de su elemento.
- **tipos anónimos (50), a través de su padre:** se recorren desde el tipo con nombre que los contiene, con el camino por
  los campos con nombre (`d_un.d_val`, `data[0].x` si es un arreglo de anónimos) y el offset sumado. Un miembro anónimo de
  C11 (sin nombre: 30) no suma al camino —sus campos son del padre— y su tamaño y alineación no se pueden escribir (no hay
  expresión): se cuentan en `saltados`. Un anónimo que ningún tipo con nombre contiene es un error del oráculo, no un
  silencio.
- **Los bitfields (79) no se pueden comprobar:** clang no admite `__builtin_offsetof` ni `sizeof` de un bitfield. El oráculo
  los **lista uno por uno** en su salida (`sin comprobar: field TAG.camino.campo: bitfield de N bits en el bit B…`) y falla si
  el IR no tiene exactamente los que dice `--bitfields` (`bitfields_sin_comprobar = 79` en `meson.build`): si el kernel
  trae otros, se revisan y se cambia el número. Lo que sí se comprueba es el `sizeof` y el `__alignof__` del tipo que los
  contiene.
- **Se saltan, y se cuentan:** los tipos con `uapi: false` o de headers que no son de la UAPI (5: `sigset_t`,
  `linux_dirent64`, `sched_param`, `user_msghdr`, `sockaddr`; sus headers son `include/linux/{dirent,socket,sched}.h` y
  `arch/x86/include/asm/signal.h`), el signo de los campos de tipo enum (10: en C++ el cast de -1 a un enum no es una
  constante) y los miembros anónimos sin nombre (30).
  **`struct sched_param` no es UAPI** (es de `include/linux/sched.h`): la libc la define ella (`{ int sched_priority; }`).
- **`SNDRV_LITTLE_ENDIAN`:** el TU lo define antes de incluir (x86_64 es little endian). `sound/asound.h` define
  `SNDRV_PCM_FORMAT_S16` y las demás sólo bajo `#ifdef SNDRV_LITTLE_ENDIAN`, y el header de userspace espera que lo defina
  quien lo incluye (alsa-lib); el IR (kernel x86_64) las resolvió a `*_LE`. Por eso no hay excepciones de `SNDRV_PCM_FORMAT_*`.
- Incluye los headers de origen de cada ítem (`include/uapi/X` → `X`, `arch/x86/include/uapi/asm/X` → `asm/X`).
- Compila en tres modos: `-std=c23`, `-x c++ -std=c++17` y `-x c++ -std=c++23` (pruebas `oraculo c23`, `oraculo c++17`,
  `oraculo c++23`, suite `oraculo`). Los headers compilan en los tres, sin errores propios del kernel en C++.
- **`src/oracle/stubs/`:** headers_install deja `#include <sys/time.h>` (`linux/input.h`, `sound/asound.h`),
  `<stdlib.h>`, `<time.h>`, `<sys/ioctl.h>` y `<sys/types.h>`: son de libc, y el oráculo compila sin libc. Los stubs
  tienen sólo `size_t`, `time_t` y que `sys/time.h` incluya `linux/time.h` (que ya define `struct timeval`: en C++ dos
  definiciones son error). Si un header nuevo de la UAPI pide más, falla el include y se suma ahí.

**Las excepciones** (`src/oracle/excepciones.txt`): `MODOS TIPO NOMBRE -- porqué`, una por ítem. Un ítem que falla sin
excepción es error; **una excepción que ya no falla también** (y la de un ítem que ya no está en el IR): así no quedan
excepciones viejas. Como el archivo está en `ir/`, cambiarlo cambia el hash de las entradas del IR. Medido el 2026-12-21
(IR con los 80 syscalls de este cambio), hay 14 líneas, todas por el contexto kernel/userspace o por el lenguaje:
`input_event.__sec` y `__usec` (en usuario es `struct timeval time`; el tamaño, 24, coincide y se comprueba), 8 campos de
`snd_pcm_mmap_status`/`_control` y `snd_pcm_sync_ptr.pad1` (el IR trae la variante `__snd_*64` porque se extrajo con
`__KERNEL__`; medido: `__SND_STRUCT_TIME64` lo define `sound/asound.h:299-301` sólo con `(__BITS_PER_LONG == 32 &&
defined(__USE_TIME_BITS64)) || defined __KERNEL__`, y en x86_64 de usuario no se cumple ninguna; además `snd_pcm_mmap_status.pad1`
es `__u32` en el IR y `int` en `__snd_pcm_mmap_status`, `asound.h:525`), y en C++ `drm_buf_map.virtual` (el header lo
llama `virt`: `virtual` es palabra reservada) y `io_uring_buf_ring.__empty_bufs` e `io_uring_task_restriction.
__empty_restrictions` (en C++ `__DECLARE_FLEX_ARRAY` es `T member[0]` y no tiene el struct vacío, `linux/stddef.h:38-41`;
estos dos aparecieron al comprobar los anónimos). Son las que midió RFC 0008 §3.3, más las de los anónimos y el signo.

**Cifras del oráculo** (2026-12-21, clang 23.1.6, IR de este cambio): C23: 14.868 aserciones sobre 3.641 constantes (593
enumeradores), 310 ioctls, 80 syscalls, 281 tipos con nombre y 50 anónimos (1.467 campos, 79 bitfields sin comprobar), en
53 headers, con 11 excepciones aplicadas; C++17 y C++23: 8.772 aserciones (sin el tamaño y el signo de las constantes) y 14
excepciones. Cada modo tarda 0,08 s (`/usr/bin/time` del binario entero).

**La prueba de sabotaje** (`oraculo sabotaje`): `--sabotaje` altera en memoria el IR (`FUTEX_WAKE` + 1,
`sizeof(struct inotify_event)` + 1 y el offset de `epoll_event.data` + 8) y exige que el oráculo vea **esos tres y
sólo esos**. Tiene un éxito propio: sale con **0 sólo si los vio exactamente**; con **3** si no (vio de menos o de más: el
oráculo no sirve), y con 1 si falló por otra cosa (un IR sin esos ítems, clang que no corre). Meson la corre sin
`should_fail`, así que un crash o cualquier otro código la hace fallar. Medido: ve los tres. Los tests unitarios de Rust
(`cargo test -p midland-ir-oracle`, 23) cubren cómo se escribe cada clase de ítem con un IR chico (los anónimos, los
bitfields, los parámetros de los ioctls), el parseo de las excepciones, la lectura de los errores de clang, de punta a punta
con un clang falso y los tres códigos de salida del sabotaje (0 con los tres, 3 con dos o con uno de más).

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
