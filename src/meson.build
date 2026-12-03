# El generador, por dominio. Un solo proyecto Meson con C23 y Rust (el proyecto y sus opciones están en el meson.build
# de la raíz).

# src/extract (C23 con libclang): lee el kernel y emite un IR por manifiesto. Da `extract` (midland-c-ir).
subdir('extract')

# src/merge (Rust): junta la base y las features en el IR que se publica (midland-ir-merge). Con cargo, en su propio
# target/ dentro del builddir. cargo corre con -C / para no ver el [patch] de un árbol de desarrollo (escribiría
# [[patch.unused]] en el Cargo.lock); desde / rustup no encuentra el rust-toolchain.toml, así que el toolchain fijado va
# explícito.
cargo = find_program('cargo')
merge = custom_target('merge',
  output: 'midland-ir-merge',
  input: [meson.project_source_root() / 'Cargo.toml', meson.project_source_root() / 'Cargo.lock'],
  command: [cargo, '-Z', 'unstable-options', '-C', '/', 'build', '--release', '--quiet', '--locked',
            '--manifest-path', meson.project_source_root() / 'Cargo.toml',
            '--target-dir', meson.current_build_dir() / 'cargo', '--artifact-dir', meson.current_build_dir()],
  env: {'RUSTC_BOOTSTRAP': '1', 'RUSTUP_TOOLCHAIN': toolchain},
  build_always_stale: true,
)
