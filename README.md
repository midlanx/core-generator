# core-generator

El generador de la UAPI de Midland y el crate que sale de ella.

- **El generador** (`src/`, `manifest/`, `kernel/`) lee el kernel de Linux fijado con libclang, sólo lo que piden los
  manifiestos (las syscalls, ioctls, constantes y structs que usa la plataforma), y publica el **IR**: un JSON
  versionado, con cada ítem marcado con la feature que lo pide.
- **midland-uapi** (`midland-uapi/`) consume ese IR y escribe el crate Rust
  [`midland-uapi`](https://crates.io/crates/midland-uapi): la UAPI del kernel, `no_std` y sin libc.

Cada versión publica las dos cosas juntas: el IR en las
[Releases](https://github.com/midlanx/core-generator/releases) (`UAPI.merged.json` y `SHA256SUMS`) y el crate en
crates.io.

Ver `CLAUDE.md`.
