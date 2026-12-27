# core-generator

La UAPI de Linux para Midland, en dos pasos de un mismo pipeline, con una sola versión (`VERSION`):

1. **[`ir/`](ir/), el generador del IR.** Lee el último Linux publicado (`ir/kernel/fetch.sh`) con libclang, sólo lo que piden los
   manifiestos (las syscalls, ioctls, constantes y structs que usa la plataforma), y escribe el **IR**
   (`UAPI.merged.json`): un JSON versionado, con cada ítem marcado con la feature que lo pide y la versión del kernel
   desde la que existe.
2. **[`uapi/`](uapi/), el generador de la UAPI.** Lee el IR (no el kernel) y rellena el crate Rust
   [`midland-uapi`](uapi/midland-uapi/), que se publica en crates.io.

Cada versión sale en una GitHub Release `vX.Y.Z` con el IR, sus entradas, el `.crate` y `SHA256SUMS`, y el crate en
crates.io. Cada paso se identifica por el hash de sus entradas (`hashFiles()` de Actions, en `.github/workflows/ir.yml` y `.github/actions/crate`): lo que ya se procesó no se repite.

Ver `CLAUDE.md`.
