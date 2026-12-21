# El generador del IR, por dominio. Un solo proyecto Meson con C23 y Rust (el proyecto y sus opciones están en
# ir/meson.build).

# src/extract (C23 con libclang): lee el kernel y emite un IR por manifiesto. Da `extract` (midland-c-ir).
subdir('extract')

# El Rust del IR, con cargo, en su propio target/ dentro del builddir. Da `merge` (src/merge, midland-ir-merge:
# junta la base y las features en un IR), `oracle` (src/oracle, midland-ir-oracle: compara el IR con los headers de la
# UAPI en C, con clang; lo corren las pruebas de ir/meson.build) y `since` (src/since, midland-ir-since: le agrega desde
# qué versión del kernel existe cada ítem). Son miembros del workspace de la raíz del repo (../Cargo.toml, con el generador de la UAPI): se
# compilan sólo esos dos paquetes (-p). cargo corre con -C / para no ver el [patch] de un árbol de desarrollo
# (escribiría [[patch.unused]] en el Cargo.lock); desde / rustup no encuentra el rust-toolchain.toml, así que el
# toolchain fijado va explícito.
cargo = find_program('cargo')
workspace = meson.project_source_root() / '..'
rust_bins = custom_target('rust',
  output: ['midland-ir-merge', 'midland-ir-oracle', 'midland-ir-since'],
  input: [workspace / 'Cargo.toml', workspace / 'Cargo.lock'],
  command: [cargo, '-Z', 'unstable-options', '-C', '/', 'build', '--release', '--quiet', '--locked',
            '--manifest-path', workspace / 'Cargo.toml', '-p', 'midland-ir-merge', '-p', 'midland-ir-oracle', '-p', 'midland-ir-since',
            '--target-dir', meson.current_build_dir() / 'cargo', '--artifact-dir', meson.current_build_dir()],
  env: {'RUSTC_BOOTSTRAP': '1', 'RUSTUP_TOOLCHAIN': toolchain},
  build_always_stale: true,
)
merge = rust_bins[0]
oracle = rust_bins[1]
since = rust_bins[2]
