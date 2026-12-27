# RFC 0008: una sola UAPI para C y Rust, y la libc sobre ella

- **Fecha:** 2026-12-20 (borrador); 2026-12-21 (decisión y reescritura).
- **Estado:** **decidido por William el 2026-12-21.** El objetivo y el camino están en §2, con sus palabras. **U1 y U2 están hechos** en core-generator (rama `feat/uapi-c-verificada`, §5.9); L1, L2 y L3 (la libc) no. Lo que queda abierto está en §8.
- **Kernel fijado:** Linux 7.2-rc4, commit `3dab139d4795f688e4f243e40c7474df00d329d9`, x86_64, allyesconfig.
- **Destino del documento:** los RFC de Midland viven en platform/docs, en `docs/rfc/` (**[MEDIDO]** `libc/CLAUDE.md:153` y `:281-282`). No se verificó que el número 0008 esté libre allá.
- **Repos involucrados:**
  - core-generator: el IR, los manifiestos, el crate `midland-uapi` y su Release.
  - midlanx-libc (en este documento, `libc/`): LLVM libc 22.1.8, libmidland-c (C y overlays), `libc/rt` (Rust), libc++ y el sysroot.
- **Evidencia:** lo que se pueda reproducir está en el repo (el oráculo, `ir/src/oracle`, y `ir/CLAUDE.md`); los datos crudos de las mediciones del borrador (2026-12-20) no se conservan en él (ver el anexo).
- **Convención:** **[MEDIDO]** = salió de un comando o de un archivo:línea, que se cita. **[INFERENCIA]** = razonamiento sin medición. **[ESTIMADO]** = una cuenta sobre datos medidos. **[PROPUESTA]** = forma concreta que propone este RFC dentro de lo decidido. Cuando falta un dato, se dice.

---

## 0. Resumen

La UAPI del kernel fijado existe hoy dos veces, y la libc la copia una tercera:

- en Rust, el crate `midland-uapi`, generado desde el IR;
- en C, la salida de `make headers_install`, que la libc corre por su cuenta;
- a mano, en `libc/rt/src` (unas 42 constantes) y en los overlays de libmidland-c (unas 44 macros) (§5.7).

**Decisión (William, 2026-12-21):** una sola UAPI. core-generator publica, en la misma Release y del mismo kernel y commit que el IR, los headers en C de headers_install, y su CI los compara contra el IR, que hace de oráculo. La libc deja de correr headers_install, baja esos headers del Release y deja de copiar la UAPI: `libc/rt` toma constantes y números de syscall de `midland-uapi`, y los overlays incluyen los headers del kernel (o, si no se puede, la copia queda verificada por un test).

La UAPI en C **se verifica** contra el IR; **no se genera** desde el IR. Generarla queda como trabajo futuro, con su costo medido (§6.1).

Lo medido que sostiene la decisión:

1. **El IR es exacto en lo que se usa.** 313 aserciones de valor y layout con 0 errores contra headers_install; los 73 `nr` coinciden con `asm/unistd_64.h`. En el IR completo (2026-12-20) difieren 12 constantes y 2 tipos, todos por contexto kernel/userspace (§5.1). Ese es el oráculo de U2, y ya existe: con el IR de hoy (80 syscalls, 3641 constantes) compara 14.868 aserciones en C23 y queda con 14 excepciones, ninguna por `SNDRV_LITTLE_ENDIAN` (§5.9).
2. **Generar la UAPI en C desde el IR es caro.** El IR cubre 52 de 1007 headers fuente, no tiene typedefs, enums con nombre, `#include`, `#if` ni macros función genéricas, y su campo `c` está retokenizado (§5.3).
3. **La libc copia a mano lo que la UAPI ya tiene**, y al IR le faltan 7 syscalls y 2 constantes que usa `libc/rt` (§5.7).

---

## 1. Contexto y problema

### 1.1 La UAPI en Rust: `midland-uapi`

Lo genera core-generator desde un IR en JSON (esquema `midland-uapi/1`), extraído del kernel fijado (`ir/linux`) con libclang 23.1.8 y filtrado por los manifiestos (`ir/manifest/*.manifest` y las features audio, senales y wayland).

- **[MEDIDO]** El IR medido el 2026-12-20 tenía 73 syscalls, 3626 constantes, 310 ioctls y 334 tipos. El de hoy (`python3 -I` sobre `ir/build/UAPI.merged.json`, 2026-12-21, con las syscalls y el `poll` que usa libmidland-c) tiene **80 syscalls, 3641 constantes, 310 ioctls y 336 tipos**.
- **[MEDIDO]** El generador "No lee el kernel: sólo el IR" (`CLAUDE.md:13-14`).
- **[MEDIDO]** La Release de cada versión lleva `UAPI.merged.json`, `UAPI.inputs`, el `.crate`, `midland-uapi.inputs` y `SHA256SUMS` (`CLAUDE.md:63-66`), y desde U1 también `UAPI.headers.tar.zst`.
- **[MEDIDO]** El crate es `#![no_std]` y sin dependencias (`uapi/midland-uapi/src/lib.rs:6`, `uapi/tests/fixture.rs:139`).

### 1.2 La UAPI en C: headers_install, corrido por la libc

**[MEDIDO]** La receta `kernel-headers` de `libc/justfile:91-98` corre `make headers_install` sobre un árbol del kernel (el submódulo `ir/linux` de un clon de core-generator, o `MIDLANX_LINUX`) y lo instala en `libc/build/sysroot/include`.

Nada liga ese árbol al IR del crate que se use: son dos caminos, y nada obliga a que coincidan.

### 1.3 La libc duplica la UAPI

**[MEDIDO]** `libc/rt/src/*.rs` define a mano números de syscall, errno, `FUTEX_*`, `CLOCK_*`, `O_*`, `AT_FDCWD`, `PR_*`, `POLLOUT` y `NSIG`, y los overlays de `libc/libc/include` definen a mano macros que también están en la UAPI (§5.7). William: "no que la libc sea una duplicacion de la uapi + posix."

---

## 2. Decisión

**Objetivo**, con las palabras de William (2026-12-21):

- "una sola UAPI": lo que ven C y Rust sale del mismo kernel fijado y no puede divergir;
- "si. eso correcto. y reusar lo que ya tiene la uapi en la libc. y no que la libc sea una duplicacion de la uapi + posix."

**Camino** (William, 2026-12-21: "si. dale. ese seira."): la opción A mejorada (§4).

- core-generator publica los headers de headers_install del mismo kernel y el mismo commit que el IR;
- su CI los compara contra el IR (el oráculo);
- la libc deja de copiar la UAPI.

**Qué no es requisito.** El borrador partía de un criterio, "sin ningún header `linux/` del kernel", que **no** pidió William: lo escribió el asistente. William (2026-12-21): "sin ningun header de linux. no es un requerimiento mio." Con eso se caen la pregunta P0, sus lecturas (a) y (b), y los niveles N1/N2/N3 del borrador. Que el sysroot tenga los headers `linux/`, `asm/` y `asm-generic/` del kernel está bien, siempre que sean los del mismo kernel y commit que el IR y estén verificados contra él.

---

## 3. Criterios de done

| | Criterio | Repo |
|---|---|---|
| **U1** | core-generator publica en su Release los headers de la UAPI en C (`make headers_install` del mismo kernel fijado y el mismo commit que el IR), como un tarball reproducible. | core-generator |
| **U2** | core-generator compara el IR contra esos headers con clang (valor de constantes, ioctls y `__NR_`; `sizeof`, alineación y `offsetof` de tipos) y falla si divergen. Con excepciones explícitas, una por ítem y con su porqué. | core-generator |
| **L1** | `libc/rt` no tiene ninguna constante de la UAPI ni número de syscall a mano: los toma de `midland-uapi`. | midlanx-libc |
| **L2** | Los overlays y el C de libmidland-c no copian nada de la UAPI: incluyen el header del kernel. Si no se puede (choque con LLVM libc), la copia queda verificada contra el kernel por un test, con el porqué escrito. | midlanx-libc |
| **L3** | La libc baja los headers del Release de core-generator en vez de correr headers_install. | midlanx-libc |

**Invariante:** los headers C y el crate de un mismo Release salen del mismo kernel y del mismo commit, y U2 los mantiene iguales en todo lo que comparten, salvo las excepciones escritas. La libc consume los dos de la **misma** versión (§4.5).

---

## 4. Diseño

### 4.1 U1: los headers en el Release

**[PROPUESTA]**

- **Dónde:** en la etapa `ir/`, que es la que ya maneja el kbuild del kernel fijado (`ir/kernel/meson.build`), como un `custom_target` de Meson que corre `make headers_install ARCH=x86_64` out-of-tree. No se reimplementa nada: es el pipeline del kernel (`scripts/headers_install.sh`, `unifdef`, los wrappers `asm/` y los `unistd_*.h` desde `syscall_64.tbl`, §5.2). **[MEDIDO]** `libc/CLAUDE.md:146`: "No rehacer lo que existe".
- **Qué:** el árbol entero que instala headers_install (1025 headers), no una clausura. Así LLVM libc, libc++, Mesa y Swift no cambian, y no hay degradaciones silenciosas por un `__has_include` que deja de encontrar un header (§5.6).
- **Asset [HECHO, 2026-12-21]:** `UAPI.headers.tar.zst` (con `include/` adentro), con su línea en `SHA256SUMS` y el mismo `UAPI.inputs` del IR (el commit del kernel y la versión de zstd son entradas). Sin la versión en el nombre, como `UAPI.merged.json`.
- **Reproducible [HECHO, MEDIDO]:** `tar --format=gnu --sort=name --mtime=@<fecha del commit del kernel> --owner=0 --group=0 --numeric-owner --mode=u=rwX,g=rX,o=rX` y `zstd -19 -T1` (no `gzip -n`: la decisión fue zstd). Dos construcciones dan el mismo sha256 (`16c55ffd…944eb8e`, 1025 archivos), también con otro `umask`, otras fechas y permisos de los archivos y desde un kernel en sparse. headers_install usa rsync sin `--delete`: el target borra `headers/` antes de instalar y depende del commit del kernel (`ir/kernel/headers-install.sh`). La prueba `tarball de headers` rearma el tarball y compara el sha256 y el listado con el árbol instalado. Detalle en `ir/CLAUDE.md`.
- **Reutilización:** su hash de entradas es el del IR (mismo kernel) más la receta, así que entra en el esquema de "no reprocesar lo que ya se hizo" (`CLAUDE.md`, sección de hashes) sin un mecanismo nuevo. [INFERENCIA] Cómo se encaja en `ir.yml` y `cd.yml` es trabajo de implementación.

### 4.2 U2: el oráculo, IR contra headers

**[HECHO, 2026-12-21]** El oráculo de U2 es `ir/src/oracle` (`midland-ir-oracle`), y se corre con `meson test` (suite `oraculo`, §5.9). Lo que sigue es lo que se propuso; lo que cambió al implementarlo está marcado.

**[PROPUESTA]**

- **Forma:** `meson test` en `ir/` o `cargo test`, no un script de Python. **[MEDIDO]** `CLAUDE.md:201`: "Nada entra sin test. Sin justfile: cada cosa con su herramienta (Meson, Cargo)".
- **Qué compara:** por **cada** ítem del IR, no sólo los usados:
  - constantes e ioctls: `static_assert(NOMBRE == valor)`, y tipo/signo según `size` y `unsigned`;
  - syscalls: `__NR_x == nr`;
  - tipos: `sizeof`, `__alignof__` y, de cada campo, `offsetof`, `sizeof` y el signo; los anónimos, a través de su padre. **Cambió al implementar:** clang no admite `offsetof` ni `sizeof` de un bitfield, así que los 79 bitfields no se comprueban: se listan uno por uno y su número está fijado (§5.9).
- **Contra qué:** el árbol del tarball de U1, con `-nostdinc`, en TUs de verificación aparte (nada de esto va a los headers publicados).
- **Modos:** `clang -std=c23`, y también `-x c++ -std=c++17` (LLVM libc) y `-std=c++23` (libc++). **[MEDIDO]** LLVM libc compila como C++17 (`build/llvm-src/libc/CMakeLists.txt:39`); 25 de los 31 archivos de su `src/` que incluyen `<linux|asm/...>` son `.cpp`. El oráculo del borrador sólo corrió en C; el de hoy corre en los tres modos (§5.9).
- **Sabotaje [HECHO]:** `--sabotaje` altera una constante, un tamaño y un offset del IR; sale con 0 sólo si el oráculo vio exactamente esos tres, con 3 si no, y con 1 si falló por otra cosa.
- **Excepciones [HECHO]:** un archivo versionado (`ir/src/oracle/excepciones.txt`), una línea por ítem, con el porqué. Un ítem en la lista que ya no diverge también hace fallar el test, para que la lista no envejezca. Las del borrador eran (§5.1 y §5.2) y hoy son otras:
  - `SNDRV_PCM_FORMAT_*` (11 constantes): **ya no son excepciones.** El header instalado las define sólo bajo `#ifdef SNDRV_LITTLE_ENDIAN`, y el header de userspace espera que lo defina quien lo incluye (como alsa-lib): el TU del oráculo lo define (x86_64 es little endian).
  - `struct input_event`: el IR tiene `__sec`/`__usec`, el instalado `struct timeval time`. Mismo tamaño (24), otra API (2 excepciones).
  - `snd_pcm_mmap_status`, `snd_pcm_mmap_control` y `snd_pcm_sync_ptr`: campos de relleno de la variante `__snd_*64` que el header de usuario no tiene, y `snd_pcm_mmap_status.pad1`, que es `__u32` en el IR y `int` en el header (9 excepciones). **[MEDIDO]** `__SND_STRUCT_TIME64` se define en `sound/asound.h:299-301` sólo con `(__BITS_PER_LONG == 32 && defined(__USE_TIME_BITS64)) || defined __KERNEL__`; era una inferencia del borrador.
  - En C++: `drm_buf_map.virtual` (el header lo llama `virt`) y, aparecidos al comprobar los tipos anónimos, `io_uring_buf_ring.__empty_bufs` e `io_uring_task_restriction.__empty_restrictions` (en C++ `__DECLARE_FLEX_ARRAY` es `T member[0]`: `linux/stddef.h:38-41`).
  - Los 5 tipos fuera de la UAPI (`sigset_t`, `linux_dirent64`, `sched_param`, `user_msghdr`, `sockaddr`; el borrador contaba 4): no están en headers_install; quedan fuera por regla, no por excepción.
  - `PR_CFI_ENABLE`, `PR_CFI_DISABLE`, `PR_CFI_LOCK`, si el IR los trae: `linux/prctl.h` instalado no compila `PR_CFI_LOCK` solo (§5.2). Es un bug del kernel, no del IR; se avisa aguas arriba. **No medido** en el oráculo: no hay excepción porque el IR de hoy no los trae.

### 4.3 L1: `libc/rt` sobre `midland-uapi`

- **[MEDIDO]** `libc/rt/Cargo.toml` es un `staticlib` con `[workspace]` propio y sin dependencias. `midland-uapi` es `no_std` y sin dependencias (§1.1): [INFERENCIA] no hay obstáculo de diseño para depender de él.
- **[PROPUESTA]** `libc/rt` depende de `midland-uapi` con versión exacta (`=X.Y.Z`), la misma del tarball de L3. Un test de la libc compara el `meta::IR_SHA256` del crate con el sha256 del IR que declara el tarball, y falla si difieren: así C y Rust, dentro de la libc, ven la misma UAPI.
- **Lo que falta en el IR para L1** (§5.7): 7 syscalls (`tgkill`, `sched_getparam`, `sched_setscheduler`, `sched_getscheduler`, `fork`, `clock_getres`, `poll`), `POLLOUT` y el número de señales. Entran por los manifiestos de core-generator.
- **Trampa de `NSIG` [MEDIDO]:** `libc/rt/src/otros.rs:14` usa `NSIG = 64`. En la UAPI instalada de x86_64, `asm/signal.h:14` define `NSIG 32` (el valor legado) y `SIGRTMAX` como `_NSIG` (línea 60) sin definir `_NSIG`; el 64 está en el header interno `arch/x86/include/asm/signal.h:11`. Hay que decidir de dónde sale (§8).
- **Lo que no es UAPI se queda en `rt`:** constantes propias (`THRD_*`, `MIDLAND_MARK`, `LLVM_TID_OFFSET`, ...) y lo que es POSIX y no del kernel.

### 4.4 L2: overlays y C de libmidland-c

- **Regla:** si un nombre está en la UAPI, el overlay incluye el header del kernel que lo define, en vez de copiarlo.
- **Si incluirlo choca con LLVM libc** (una redefinición con otro texto, o un header que redefine tipos de la libc), la copia se queda, pero:
  - un test la compara contra el header del kernel, con `_Static_assert` de valor en una TU que incluye los dos lados por separado;
  - al lado de la copia, un comentario con el porqué y el nombre del test.
- **Lo que no es UAPI se queda:** **[MEDIDO]** `MNT_*` y `UMOUNT_NOFOLLOW` (`include/sys/mount.h`) no están en `sysroot/include/{linux,asm-generic}`; son de la libc.
- **Trampas medidas que afectan a L2** (§5.6): la guarda `_LINUX_FCNTL_H` de `include/sys/signalfd.h:11-18`; macros que LLVM libc y la UAPI definen con el mismo valor y distinto texto (`O_WRONLY`); y `SO_RCVTIMEO`/`SO_SNDTIMEO`, que la UAPI sólo define fuera de `__KERNEL__` y que en 32 bits dependen de `sizeof(time_t)`.

### 4.5 L3: la libc baja los headers del Release

**[PROPUESTA]**

- La receta que hoy es `kernel-headers` (`libc/justfile:91-98`) baja `uapi-headers-X.Y.Z.tar.gz` del Release de la versión fijada, verifica su línea de `SHA256SUMS` y lo desempaqueta en `build/sysroot/include`. Falla ruidoso si falta el asset o el sha256 no coincide (**[MEDIDO]** "Fallar ruidoso", `libc/CLAUDE.md:144`).
- La versión de core-generator se fija en **un solo lugar** de la libc, y de ahí salen la del tarball y la del crate de L1.
- La libc deja de necesitar un árbol del kernel (hoy lo pide la receta, §1.2).
- Lo publicado no depende de CMake. **[MEDIDO]** El SDK es sólo Meson (`libc/CLAUDE.md:57-59`).

---

## 5. Lo medido

Salvo §5.7 y §5.9, todo es del 2026-12-20, sobre un IR `UAPI.merged.json` de entonces (73 syscalls, 3626 constantes) y el sysroot de `libc/build/sysroot/include`. Los comandos de esas mediciones eran scripts de una carpeta temporal que no se conserva; lo que se puede reproducir hoy es el oráculo (§5.9).

### 5.1 Exactitud del IR contra headers_install (el oráculo)

**Ítems usados por los consumidores** (un script del borrador, no conservado):

- 313 aserciones (valor de constante e ioctl, `sizeof`, `alignof`, `offsetof`, `__NR_`), compiladas con `clang-23 -fsyntax-only` contra headers_install, sólo en C. **0 errores.**
- Los 73 `nr` del IR son iguales a los `__NR_` de `asm/unistd_64.h`.
- **Sabotaje:** con `FUTEX_WAKE==7` y `sizeof(inotify_event)==99`, dio los 2 errores esperados.

**IR completo** (el oráculo del borrador, no conservado; reemplazado por `ir/src/oracle`, §5.9):

- **Constantes:** 3626 aserciones, 12 fallas, todas `SNDRV_PCM_FORMAT_*` (`sound/asound.h:239-262`, bajo `#ifdef SNDRV_LITTLE_ENDIAN`).
- **Layout:** 1844 aserciones sobre 272 tipos UAPI no anónimos, 5 errores, en 2 tipos: `input_event` (`linux/input.h:26-38`) y `snd_pcm_sync_ptr`.

**Conclusión:** la brecha es de **cobertura** y de **contexto kernel/userspace**, no de exactitud.

### 5.2 Qué hace headers_install

- Fuente: 1007 `.h` en `include/uapi` y `arch/x86/include/uapi`. Instalado: 1025 headers, 225.368 líneas, en 14 directorios (`linux/` 798, `asm/` 66, `asm-generic/` 37, `drm/` 34, ...). Los 18 extra son 14 wrappers `asm/X.h`, los 3 `unistd_{32,64,x32}.h` y `linux/version.h`.
- Pasos (`scripts/headers_install.sh` y Makefiles del kernel): chequeo de SPDX (`GPL-2.0 WITH Linux-syscall-note`), `sed` (quita `__user`, `__force`, ...; reescribe `__packed`, `inline`, `asm`; quita `_UAPI` de las guardas), `unifdef -U__KERNEL__`, chequeo de `CONFIG_`, y generación de wrappers, `unistd_*.h` (desde `syscall_64.tbl`) y `linux/version.h`.
- `unistd_64.h`: 385 `__NR_`. Las 385 filas `common,64` de `syscall_64.tbl` son idénticas en nombre y número.
- `usr/include/Makefile` lista 66 headers "uses-libc".
- **No es una verdad perfecta.** `linux/prctl.h:415-417` usa `_BITUL` y sólo incluye `linux/types.h`:

  ```
  printf '#include <linux/prctl.h>\nunsigned long x = PR_CFI_LOCK;\n' | clang-23 -x c -std=c23 -fsyntax-only -nostdinc -isystem <sysroot> -
  ```

  da `error: use of undeclared identifier '_BITUL'`. Llega a todos los clientes por `sys/prctl.h:16` de LLVM libc. El `hdrtest` del kernel no lo ve.

### 5.3 Qué tiene el IR y qué no

Sirve para U2 (qué se puede comparar) y para el trabajo futuro (§6.1).

**Tiene:**

- 3626 constantes (3033 `#define`, 593 enumeradores; hoy 3641: 3048 y 593), con `value`, `size`, `unsigned`, `header`, `line`, `gate` y `desde`.
- 334 tipos (303 struct, 31 union; 50 anónimos, 10 packed, 8 con bitfields; hoy 336: 305 y 31, con los mismos 50, 10 y 8), con `offset_bits`, `bit_width` y tipo por campo.
- 310 ioctls (13 con parámetros, como `EVIOCGNAME(len)`).
- 73 syscalls con `nr` (hoy 80).
- Cobertura: 52 de los 1007 headers UAPI (55 con 3 internos del kernel).

**No tiene:** typedefs ni enums con nombre (los campos van canonizados: `unsigned int`, no `__u32`); macros función genéricas (`_IO*`, `_IOC_DIR`, `FUTEX_OP`, `MKDEV`, `_BITUL`); el cuerpo original de las macros (**el `c` está retokenizado**: `O_WRONLY` tiene `c = '( 1 << 0 )'`, el header dice `(1 << 0)`); aristas `#include`, `#if`, guardas ni orden; el contexto userspace (se extrae con las banderas de kbuild); la licencia SPDX por header.

Cuerpos que nombran macros ausentes: 29 constantes de `linux/mman.h` y `linux/memfd.h` usan `HUGETLB_FLAG_ENCODE_*`, y el IR tiene 0 de las 15 de `asm-generic/hugetlb_encode.h`.

### 5.4 Qué piden los consumidores

| Consumidor | Headers UAPI directos | Notas |
|---|---|---|
| libmidland-c | 11: `linux/{futex,sched,stat,utime,eventfd,inotify,signalfd,memfd,mount}.h`, `asm/{ioctl,ioctls}.h` | 82 TUs. `linux/errno.h` le llega por `errno.h:16` de LLVM libc en 65; `asm/unistd.h`, por `sys/syscall.h:14` en 29. |
| LLVM libc 22.1.8 (C++17) | 17, clausura de 49 | Reexporta la UAPI por 5 "puertas": `errno.h:16`, `sys/syscall.h:14`, `sys/prctl.h:16`, `sys-mman-macros.h:16` (con `#error` si falta `linux/mman.h`) y `sys-wait-macros.h:12`. |
| libc++ / libc++abi / libunwind | `linux/futex.h`, `linux/random.h` | Sin `linux/random.h`, `entropy()` devuelve 0 en silencio (`random.cpp:31,137`). |
| Mesa (radv) | `linux/{types,ioctl,futex,memfd,wireless,udmabuf,dma-heap,magic,limits,fcntl}.h` | Su `include/drm-uapi` necesita `linux/types.h`, `asm/ioctl.h`, `linux/ioctl.h` y `linux/const.h`. `meson.build:1614-1616` detecta `linux/futex.h` y `linux/udmabuf.h`. |
| Swift 6.3.3 + libdispatch | `linux/{futex,sockios,limits,...}.h` | Usa 11 `FUTEX_*`, `SIOCINQ`, `SIOCOUTQ`, `PATH_MAX` y 5 `__NR_`. |

[INFERENCIA] Por eso U1 publica el árbol entero: los consumidores de terceros piden headers que ningún manifiesto cubre, y algunos degradan en silencio si falta uno.

### 5.5 La brecha (costo de generar desde el IR)

Medida sobre la clausura que pedían los niveles del borrador (datos no conservados). Hoy sirve como costo del trabajo futuro (§6.1), no como criterio.

| Alcance | Símbolos usados / en IR / faltan | Syscalls usadas / en IR / faltan | Headers de la clausura / con algo en el IR |
|---|---|---|---|
| libmidland-c (+ puertas) | 75 / 64 / 11 | 45 / 23 / 22 | 42 / 17 |
| + LLVM libc | 247 / 200 / 47 | 155 / 55 / 100 | 60 / 21 |
| + libc++, Mesa, Swift | 294 / 221 / 73 | 156 / 55 / 101 | 70 / 23 |

- De los 60 headers de la segunda fila, 39 tienen 0 ítems en el IR; por clase de símbolo, 33 son sólo datos, 16 plantilla pura y 11 mixtos.
- Lo que no se resuelve creciendo los manifiestos: typedefs, enums con nombre, macros función, `#if` y red de includes.
- Las cifras de "headers con algo en el IR" no están reconciliadas entre mediciones (21 en `brecha.json`, 22 en `closure.txt`).

### 5.6 Trampas medidas

1. **Guarda `_LINUX_FCNTL_H`** (`libc/libc/include/sys/signalfd.h:11-18`), que vacía `linux/fcntl.h`. Un `.c` con `<fcntl.h>` y luego `<linux/fcntl.h>` compila hoy (rc=0): el conflicto que la justifica podría estar desactualizado. Afecta a L2.
2. **Mismo valor, otro texto.** `asm-generic/fcntl.h:20` dice `(1 << 0)` y `llvm-libc-macros/linux/fcntl-macros.h:47` dice `00000001`. No se midió el efecto con `-Werror`. Afecta a L2.
3. **Degradación silenciosa** por `__has_include` o `check_header`: libc++ y Mesa (§5.4). Afecta a U1 (por eso el árbol entero).
4. **Contexto userspace:** `asm-generic/socket.h` (8 macros sólo fuera de `__KERNEL__`, `:153-172`), `MKDEV` (`linux/kdev_t.h`, sólo bajo `#ifndef __KERNEL__`), `HZ` (`CONFIG_HZ` en el kernel, 100 en la UAPI), `linux/stat.h:7`, `input_event` y `SNDRV_PCM_FORMAT_*`. Afecta a U2 (excepciones) y al crate.
5. **Gates del IR:** `rt_sigprocmask` y `signalfd4` están bajo la feature `senales`, y `mlockall` bajo `audio`. Afecta a L1 si `rt` los necesita.

### 5.7 Lo medido el 2026-12-21

**Copias de la UAPI en `libc/rt/src`.** Comando: `grep -nE '^\s*(pub(\([a-z]+\))? )?const [A-Z_0-9]+\s*:' libc/rt/src/*.rs`, filtrado a mano por nombres de la UAPI.

- 42 nombres distintos de la UAPI (algunos repetidos en varios archivos): 17 `SYS_*` (read, write, openat, close, getpid, gettid, futex, prctl, exit, exit_group, tgkill, sched_getparam, sched_setscheduler, sched_getscheduler, fork, clock_getres, poll), 10 errno (`EINVAL`, `EAGAIN`, `ESRCH`, `EPERM`, `EDEADLK`, `EBUSY`, `ETIMEDOUT`, `ERANGE`, `ENOMEM`, `EINTR`), 5 `FUTEX_*`, `CLOCK_REALTIME`, `CLOCK_MONOTONIC`, 3 `O_*`, `AT_FDCWD`, `PR_SET_NAME`, `PR_GET_NAME`, `POLLOUT` y `NSIG`.
- Una cuenta anterior, de un grep más rápido, daba "unas 45". La cifra exacta la da el trabajo de L1.

**Copias de la UAPI en los overlays (`libc/libc/include`).** Comando: `grep -rnE '^\s*#\s*define\s+(F_SEAL_|F_[A-Z]*PIPE_SZ|F_ADD_SEALS|F_GET_SEALS|TFD_|LOCK_|SO_|PRIO_|PATH_MAX|NAME_MAX|PT_GNU_)' libc/libc/include`.

- 44 `#define`: 6 `F_SEAL_*`, `F_ADD_SEALS`, `F_GET_SEALS`, `F_SETPIPE_SZ`, `F_GETPIPE_SZ`, 4 `TFD_*`, 4 `LOCK_*`, 17 `SO_*`, 3 `PRIO_*`, `PATH_MAX`, `NAME_MAX` y 4 `PT_GNU_*`.
- Una cuenta anterior daba "unas 50". El grep sólo busca esos prefijos: puede haber más. La cifra exacta la da el trabajo de L2.

**Lo que le falta al IR para L1.** Comando: `python3 -I` sobre `UAPI.merged.json`, buscando cada nombre en `syscalls` y `constants`.

- Faltan 7 syscalls: `tgkill`, `sched_getparam`, `sched_setscheduler`, `sched_getscheduler`, `fork`, `clock_getres` y `poll`.
- Faltan `POLLOUT` (está en `asm-generic/poll.h:8`) y `NSIG`/`_NSIG`.
- Las otras 10 syscalls y el resto de las constantes de `rt` sí están.
- `_NSIG` no está definido en la UAPI instalada de x86_64 (§4.3): `grep -rn 'define\s*_NSIG\b\|define\s*NSIG\b'` sobre `sysroot/include/{asm,asm-generic,linux}` da `asm/signal.h:14` (`NSIG 32`) y `asm-generic/signal.h:7` (`_NSIG 64`), y `asm/signal.h` de x86 no incluye `asm-generic/signal.h`.

### 5.9 Lo medido el 2026-12-21: U1 y U2 implementados

Comandos: `cd ir && meson compile -C build && meson test -C build --print-errorlogs` (kernel 3dab139d, clang 23.1.6). 15 pruebas, todas en verde. Más lo marcado.

- **IR de hoy** (`python3 -I` sobre `ir/build/UAPI.merged.json`): 80 syscalls, 3641 constantes (593 enumeradores), 310 ioctls (13 con parámetros), 336 tipos (305 struct, 31 union; 50 anónimos).
- **Tarball:** 1025 archivos, sha256 `16c55ffd…944eb8e`, reproducible (§4.1). La prueba `tarball de headers` falla con un header de más o de menos en el árbol y con otra compresión, y pasa con lo real.
- **Oráculo en C23:** 14.868 aserciones en 53 headers sobre 3641 constantes, 310 ioctls, 80 syscalls, 281 tipos con nombre y 50 anónimos (1467 campos); 11 excepciones aplicadas. En C++17 y C++23: 8772 aserciones y 14 excepciones (sin el tamaño y el signo de las constantes, que en C++ no son los del IR). Cada modo tarda 0,08 s.
- **Qué compara de cada campo:** `offsetof`, `sizeof` y, en un entero que no es un enum, el signo. Los 50 tipos anónimos se comprueban a través de su padre; los 30 miembros anónimos sin nombre sólo por sus campos (no hay expresión para su tamaño). El signo de 10 campos enum no se compara (en C++ el cast de -1 a un enum no es constante). Al ampliar así aparecieron 3 diferencias nuevas, que son las excepciones nuevas de §4.2.
- **Bitfields:** 79 no comprobables con clang. El oráculo los lista uno por uno con su porqué y falla si no son 79 (`bitfields_sin_comprobar` en `ir/meson.build`; **medido** con 78: falla). Lo que sí se comprueba es el tamaño y la alineación del tipo que los contiene.
- **Parámetros de ioctl:** los 13 ioctls con parámetros se llaman con valores impares y distintos por posición (`EVIOCGBIT(5, 7)`).
- **Sabotaje:** el oráculo ve los tres ítems alterados y ninguno más (sale con 0); con un clang falso que ve de menos o de más, sale con 3 (prueba unitaria).
- **Dónde corre:** `ir/extraer.sh` llama a `meson test`, así que el oráculo corre en `.github/workflows/ir.yml` (push a `main`) y en el job `ir` del CD, sólo cuando las entradas del IR no están en la caché ni en una Release. **No corre en los PR.**
- **No medido:** que el sha256 del tarball sea el mismo en el CI (otra versión de zstd); `ir-de-release.sh` contra una Release real (sí contra un `curl` de mentira: `meson test ir-de-release`).

### 5.8 Lo que hacen otros

- **Bionic** [MEDIDO por resúmenes de WebFetch, sin números de línea fiables]: sanea el texto de los headers con un parser propio (`cpp.py`, `clean_header.py`), con reglas declarativas (`defaults.py`); deriva sus syscalls de los `unistd*.h`; no verifica la ABI. Evitar: renombres que cambian la superficie (`sigaction` → `__kernel_sigaction`) y dependencias de `bits/` de la libc dentro de la UAPI.
- **linux-raw-sys** [MEDIDO, clon en 3b15c17]: usa headers_install como entrada y le pasa bindgen; desactiva los tests de layout (`.layout_tests(false)`); su CI sólo verifica reproducibilidad, no exactitud.
- **musl y Zig** [MEDIDO sobre Zig 0.16.0 local; git.musl-libc.org no fue accesible]: Zig vendoriza headers_install (Linux 6.19) y genera los números de syscall con una herramienta propia; escribe a mano `std.os.linux` con aserciones puntuales. musl no incluye `linux/` en su núcleo salvo tres excepciones, y separa el struct del kernel (`kstat`) del público.
- **Lección [INFERENCIA]:** nadie genera hoy la UAPI en C desde un IR semántico, y nadie verifica layout por ítem entre dos representaciones. Lo decidido (publicar headers_install y verificarlo contra el IR) es lo que hacen los demás más la verificación que les falta.

---

## 6. Alternativas

### 6.1 Trabajo futuro: generar la UAPI en C desde el IR (B y D1)

- **B:** todo el árbol `linux/`, `asm/` y `asm-generic/` sale del IR, sin texto del kernel.
- **D1:** los datos salen del IR y el texto de preprocesador (cadena de `linux/types.h`, `asm-generic/ioctl.h`, `asm/unistd.h`, wrappers, `FUTEX_OP`, `MKDEV`) sale saneado por los scripts del kernel y entra al IR como bloques `verbatim`; los `__NR_` salen de `syscall_64.tbl` llevada al IR.

**Costo medido o estimado sobre datos medidos** (§5.3, §5.5):

- Extensiones del IR: cuerpo original de las macros (el `c` está retokenizado), enums con nombre, typedefs (57 a 59 en la clausura de LLVM libc), macros función (28 a 37), `#include`, `#if`, nombre de typedef de los structs anónimos, contexto userspace. B además: atributos y sintaxis no recuperables desde un layout (`__struct_group`).
- Manifiestos [ESTIMADO]: para la clausura de LLVM libc, 135 a 150 directivas si todo pasa por el manifiesto (+75 a 80% sobre el base), o 17 a 32 si los `__NR_` salen de la tabla. Unas 300 constantes más en el crate publicado.
- D1: al menos 22 plantillas de texto, más 11 headers mixtos.
- Horas: no medidas.

**Por qué no ahora:** U2 da la garantía de "una sola UAPI" (C y Rust no pueden divergir sin que falle el CI) con una fracción del costo. Generar desde el IR sólo agregaría que el "desde" y los gates lleguen a C. Si se retoma, U2 ya es el oráculo que necesitaría.

### 6.2 Absorbida: D2 (saneo del texto en core-generator, con el IR como oráculo)

Era "A con un filtro y otro dueño". Lo que tenía de valioso (que core-generator, y no la libc, produzca el texto; que el IR lo verifique) es exactamente U1 + U2. El filtro a una clausura se descarta por la degradación silenciosa (§5.6.3).

### 6.3 Descartadas

- **C: namespace propio (`midland/uapi/*.h`, `MIDLAND_*`).** Agrega una tercera representación en lugar de quitar una, y no evita los headers del kernel: **[MEDIDO]** libmidland-c recibe `linux/errno.h` por `errno.h:16` de LLVM libc en 65 de 82 TUs, y los overlays públicos existen para reexportar los nombres del kernel a Mesa y libdispatch.
- **FFI de `midland-uapi` hacia C** (cbindgen o similar). Pierde las macros función (`_IO*`, `FUTEX_OP`, `MKDEV`), que los consumidores usan por nombre; pierde el texto y el tipo del literal; pierde el layout de los bitfields (**[MEDIDO]** el backend Rust vuelve opacos los 8 tipos con bitfields, `uapi/src/emit/types.rs:48-53`); y obliga a tener Rust para compilar C.
- **Reemplazar LLVM libc por este camino.** La UAPI no es la libc; reemplazar piezas de LLVM libc es el núcleo en Rust (RFC 0007), no este RFC.

---

## 7. Plan

Cada paso termina con sus tests en verde y un informe que separa lo MEDIDO de la INFERENCIA.

1. **U1** (core-generator) **[HECHO]**: `custom_target` de headers_install en `ir/`, tarball reproducible (prueba `tarball de headers`), asset y línea en `SHA256SUMS`.
2. **U2** (core-generator) **[HECHO]**: el oráculo como `meson test`, en C y C++, con sabotaje y el archivo de excepciones de §4.2. Va antes que L1, porque los ítems que se sumen al IR para L1 entran ya verificados.
3. **Manifiestos para L1** (core-generator): las 7 syscalls, `POLLOUT` y la decisión sobre `_NSIG` (§8). U2 los verifica.
4. **L3** (libc): la receta baja el tarball del Release y verifica el sha256; un solo lugar fija la versión.
5. **L1** (libc): `rt` depende de `midland-uapi` con la misma versión; se borran las constantes a mano; test de `IR_SHA256`.
6. **L2** (libc): inventario exacto de las copias en overlays y en el C de libmidland-c; cada una pasa a `#include` del header del kernel o queda con su test y su porqué.

---

## 8. Preguntas abiertas

- **Contexto userspace.** El IR se extrae en contexto de kernel. Para U2, ¿basta con excepciones por ítem (`SNDRV_PCM_FORMAT_*`, `input_event`, `snd_pcm_sync_ptr`), o se agrega un pase del extractor con `-U__KERNEL__` cuando entren `asm-generic/socket.h`, `linux/kdev_t.h`, `asm-generic/param.h` o `linux/stat.h`? Y para L1: ¿de dónde sale el número de señales (`_NSIG` 64 interno, `NSIG` 32 legado de la UAPI de x86_64)?
- **Licencia.** El tarball redistribuye headers `GPL-2.0 WITH Linux-syscall-note` en el Release de core-generator. Es una decisión legal; este RFC no la toma.
- **Arquitecturas.** ¿Sólo x86_64, o un tarball por arquitectura (arm64, riscv64) más adelante, con su IR?
- **Distribución.** Nombre y formato del asset; si lleva la `VERSION` del repo; dónde fija la libc la versión; qué hace la libc sin red (¿caché local por sha256?).
- **Efecto en el crate.** Lo que se agregue al manifiesto base para L1 entra en `midland-uapi` publicado. ¿Manifiesto base o una feature? **[MEDIDO]** Una feature nueva exige su línea en `[features]` del `Cargo.toml` (`ir/CLAUDE.md:150`).
- **Gates.** Si `rt` necesita algo bajo `senales` o `audio`, ¿activa esas features o se mueven esos ítems al base?
- **`-Werror` y redefiniciones** (L2): ¿se acepta una redefinición con el mismo valor y otro texto, o se trata como choque y se resuelve con copia verificada?

---

## 9. Límites

- El oráculo de hoy corre sobre el IR de la extracción local, no sobre el de una Release publicada, y los 79 bitfields no se comprueban (§5.9).
- La reproducibilidad del tarball se midió en local (zstd 1.6.0 de Fedora); en el CI, con otro zstd, el sha256 puede ser otro.
- Las cifras de §5.7 son de grep: no separan comentarios, código muerto ni ramas por arquitectura.
- Mesa y Swift se midieron sin los overlays de libmidland-c; no se resolvió qué archivos entran en radv ni qué modulemap usa Swift.
- Bionic se leyó por resúmenes; musl git no fue accesible.
- Costos en tiempo: no medidos.

---

## Anexo: evidencia

**En este repo:** el oráculo (`ir/src/oracle`), sus excepciones (`ir/src/oracle/excepciones.txt`), el tarball (`ir/kernel/headers-tar.sh`, `ir/kernel/headers-install.sh`, `ir/kernel/test-headers-tar.sh`) y lo medido de §5.9 en `ir/CLAUDE.md`.

**No conservado:** los datos crudos de las mediciones del borrador (2026-12-20: la brecha, las aserciones de los consumidores, las clausuras, los barridos, el clon de linux-raw-sys), que estaban en una carpeta temporal y tenían rutas locales. Las cifras de §5.1 a §5.8 quedan como se midieron, con su comando cuando lo había; para reproducir lo de U2 hoy, `meson test` en `ir/`.

**Repos (sólo lectura):**

- `CLAUDE.md:13-14,63-66,201`; `ir/CLAUDE.md:146-150`; `ir/kernel/meson.build`; `uapi/midland-uapi/src/lib.rs:6`; `uapi/src/emit/types.rs:48-53`.
- `libc/justfile:91-98`; `libc/CLAUDE.md:57-59,144-146,153,281-282`; `libc/libc/rt/Cargo.toml`; `libc/libc/rt/src/*.rs`; `libc/libc/include/`.
- `libc/build/sysroot/include` (incluidos `linux/prctl.h:5,415-417`, `asm/signal.h:14,60`, `asm-generic/signal.h:7`, `asm-generic/poll.h:8`).

---

## Historia

- **2026-12-20, borrador:** preguntaba si se podía generar la UAPI en C desde el IR para reemplazar a headers_install, con un criterio N1 "sin ningún header `linux/` del kernel" que no había pedido William, y una pregunta P0 sobre cómo leerlo. Pasó dos revisiones adversariales.
- **2026-12-21, decisión:** William aclaró que ese criterio no es suyo, fijó el objetivo (una sola UAPI; la libc reusa la UAPI en vez de duplicarla) y eligió el camino A mejorado. Este documento se reescribió para reflejarlo: se sacaron P0, las lecturas (a)/(b), los niveles N1–N3 y las preguntas que dependían de ellos; B y D1 pasaron a trabajo futuro, D2 quedó absorbida y se agregó lo medido el 2026-12-21.
- **2026-12-21, U1 y U2:** implementados en core-generator (tarball reproducible de headers_install, oráculo en tres modos con sabotaje y excepciones). Una revisión adversarial pidió comprobar los tipos anónimos a través de su padre, el tamaño y el signo de cada campo, definir `SNDRV_LITTLE_ENDIAN` en el oráculo y probar el tarball y `ir-de-release.sh`; las cifras de §4.2, §5.3 y §5.9 son las de después de eso.
