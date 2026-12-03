# midland2/core/generator

El generador de la UAPI de Midland. Lee el kernel de Linux fijado con libclang, sólo lo que piden los manifiestos
(las syscalls, ioctls, constantes y structs que usa la plataforma), y publica el **IR**: un JSON versionado, con cada
ítem marcado con la feature que lo pide y la versión del kernel desde la que existe.

El IR lo consumen los backends, cada uno en su repo. El primero es [core/uapi](https://gitlab.com/midland2/core/uapi),
que escribe el crate Rust `midland-uapi`. Ningún backend necesita el kernel.

Ver `CLAUDE.md`.
