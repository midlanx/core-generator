# midland-uapi: el proyecto que consume el IR del generador (UAPI.merged.json) y escribe el crate midland-uapi, no_std y
# sin libc. Vive en el mismo repo que el generador, pero no es parte de él: sólo lee su salida.
#
#   midland-uapi-rust   el IR → el crate (build/midland-uapi), con quote, syn y prettyplease
#   midland-uapi-clang  la prueba del crate contra clang: cada constante e ioctl del crate contra la macro de C
#
# Con cargo, en su propio target/ dentro del builddir y con -C /, como src/merge.
uapi_bins = custom_target('midland-uapi-bins',
  output: ['midland-uapi-rust', 'midland-uapi-clang'],
  input: [meson.project_source_root() / 'Cargo.toml', meson.project_source_root() / 'Cargo.lock'],
  command: [cargo, '-Z', 'unstable-options', '-C', '/', 'build', '--release', '--quiet', '--locked', '-p', 'midland-uapi-rust',
            '--manifest-path', meson.project_source_root() / 'Cargo.toml',
            '--target-dir', meson.current_build_dir() / 'cargo', '--artifact-dir', meson.current_build_dir()],
  env: rust_env,
  build_always_stale: true,
)

if extraer
# El crate, desde el IR del generador: <builddir>/midland-uapi/crate (la ruta que usan las pruebas).
crate = custom_target('crate',
  output: 'crate',
  input: [ir, 'disponibilidad.tsv'],
  command: [uapi_bins[0], '@INPUT0@', '@OUTPUT@', '@INPUT1@'],
  build_by_default: true,
)
subdir('tests')
endif
