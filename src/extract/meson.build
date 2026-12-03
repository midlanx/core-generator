# src/extract, la extracción del generador: C23 con libclang, herramienta del host. El proyecto y sus opciones (C23, -Werror, ASan y UBSan)
# están en el meson.build de la raíz.

# C23 estricto + la API POSIX del host (realpath, chdir, strdup, PATH_MAX).
add_project_arguments('-D_POSIX_C_SOURCE=200809L', '-D_DEFAULT_SOURCE', language: 'c')

# Herramienta del HOST: lee el kernel con libclang y emite el IR. Ver docs/07-poc-extractor.md.
cc = meson.get_compiler('c')
# libclang: en Fedora está en el lib del sistema; en Debian (la imagen del CI), en el directorio de LLVM, que da
# llvm-config.
llvm_config = find_program('llvm-config', required: false)
clang_dirs = []
clang_inc = []
if llvm_config.found()
  clang_dirs += run_command(llvm_config, '--libdir', check: true).stdout().strip()
  clang_inc += run_command(llvm_config, '--includedir', check: true).stdout().strip()
endif
libclang_lib = cc.find_library('clang', dirs: clang_dirs, required: true)
if not cc.has_header('clang-c/Index.h', args: clang_inc.length() > 0 ? ['-I' + clang_inc[0]] : [])
  error('falta clang-c/Index.h (paquete clang-devel / libclang-dev)')
endif
libclang = declare_dependency(dependencies: libclang_lib, include_directories: clang_inc.length() > 0 ? include_directories(clang_inc[0], is_system: true) : [])

# La lógica pura (sin libclang): el evaluador de enteros de C, las constantes e ioctls, el modelo del análisis,
# el manifiesto, la tabla de syscalls, los descriptores de tipo y el JSON. La prueban las unit tests
# (tests/meson.build), que no enlazan libclang.
puro = static_library('extract-puro',
  'an_model.c',
  'cexpr.c',
  'defs.c',
  'json.c',
  'manifest.c',
  'syscall.c',
  'tdesc.c',
  'util.c',
)
puro_dep = declare_dependency(link_with: puro, include_directories: include_directories('.'))

# Los adaptadores de libclang: de los cursores del TU a las interfaces de la parte pura.
adaptador = static_library('extract-adaptador',
  'analysis.c',
  'macros.c',
  'sysfind.c',
  'types.c',
  dependencies: [puro_dep, libclang],
)
adaptador_dep = declare_dependency(link_with: adaptador, dependencies: [puro_dep, libclang])

extract = executable('midland-c-ir',
  'main.c',
  dependencies: adaptador_dep,
  install: false,
)

subdir('tests')
