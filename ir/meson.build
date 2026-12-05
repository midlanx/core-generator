# El generador del IR (ir/ de core-generator): lee el kernel fijado (el submódulo ir/linux) según los manifiestos
# (manifest/) y emite el IR, que consume el generador de la UAPI (../uapi: el crate midland-uapi). Sólo se procesa lo
# que piden los manifiestos. El proyecto Meson es ir/; la versión (../VERSION), el toolchain de Rust
# (../rust-toolchain.toml) y el workspace de Cargo (../Cargo.toml) son de la raíz del repo, compartidos con uapi/.
#
#   git submodule update --init --checkout --depth 1 ir/linux   # el kernel fijado (desde la raíz del repo)
#   cd ir && CC=clang meson setup build && meson compile -C build   # el IR: ir/build/UAPI.merged.json
#   meson test -C build                                         # las pruebas
#
# El generador, por dominio (src/):
#   src/extract  C23 con libclang: lee el kernel y emite un IR por manifiesto (midland-c-ir);
#   src/merge    Rust: junta la base y las features en un solo IR, cada ítem con su gate (midland-ir-merge);
#   src/since    Rust: le agrega a cada ítem desde qué versión del kernel existe (midland-ir-since).
# Lo del kernel (kbuild y kernel.config) está en kernel/. Cada paso corre la herramienta propia: make, cargo y clang.
project('midland-generator', 'c',
  version: files('../VERSION'),
  meson_version: '>= 1.4',
  default_options: [
    'c_std=c23',
    'warning_level=3',
    'werror=true',
    'buildtype=debugoptimized',
    'b_sanitize=address,undefined',
    'b_lundef=false',  # requerido por los sanitizers con clang
  ],
)

fs = import('fs')
kernel = meson.project_source_root() / 'linux'
hay_kernel = fs.is_file(kernel / 'Makefile')
extraer = get_option('extraer').require(hay_kernel,
  error_message: 'falta el kernel fijado en ir/linux/: git submodule update --init --checkout --depth 1 ir/linux').allowed()
# La disponibilidad (`desde`) sólo tiene sentido sobre un IR extraído; con auto, va siempre que se extrae.
disponibilidad = get_option('disponibilidad').require(extraer,
  error_message: 'la disponibilidad se calcula sobre el IR extraído: falta -Dextraer').allowed()

# El código del generador (src/meson.build): src/extract (C23), src/merge y src/since (Rust). Da `extract`, `merge` y
# `since`. cargo usa el toolchain fijado de rust-toolchain.toml (el de la raíz del repo).
toolchain = ''
foreach l : fs.read('../rust-toolchain.toml').split('\n')
  if l.startswith('channel')
    toolchain = l.split('"')[1]
  endif
endforeach
subdir('src')

# Los manifiestos: la base y una feature por manifiesto. Con -Dsmoke=true (el smoke, en local), la base es el manifiesto
# mínimo y la única feature es wayland, la más chica.
if get_option('smoke')
  base = 'manifest/smoke.manifest'
  features = ['wayland']
else
  base = 'manifest/base.manifest'
  features = ['audio', 'senales', 'wayland']
endif

# Los .c del kernel que nombran los manifiestos (`src` y `tu`): src/extract los lee con las banderas reales de kbuild.
manifests = [base]
foreach f : features
  manifests += 'manifest/features/' + f + '.manifest'
endforeach
objs = []
foreach m : manifests
  foreach l : fs.read(m).split('\n')
    w = l.split('#')[0].strip().split()
    if w.length() >= 2 and (w[0] == 'src' or w[0] == 'tu')
      o = w[1].replace('.c', '.o')
      if o not in objs
        objs += o
      endif
    endif
  endforeach
endforeach

if extraer
# Sólo para extraer del kernel: kbuild (make) y sus scripts.
make = find_program('make')
python = find_program('python3')
sh = find_program('sh')
nproc = run_command('nproc', check: true).stdout().strip()
rev = run_command('git', '-C', kernel, 'rev-parse', 'HEAD', check: true).stdout().strip()

# 1. kbuild: el kernel fijado configurado (allyesconfig, con kernel.config encima) fuera del árbol, en build/kernel.
subdir('kernel')

# 2. src/extract sobre el kernel: un IR (JSON) por manifiesto.
ir_base = custom_target('ir-base',
  output: 'UAPI.json',
  input: [base, kernel_cc, syscalls_h],
  command: [extract, '--kernel', kernel, '--kbuild', kernel_dir, '--tbl', '@INPUT2@', '--rev', rev,
            '--config', 'allyesconfig', '--manifest', '@INPUT0@', '--manifest-sha256', fs.hash(base, 'sha256'),
            '--out', '@OUTPUT@'],
)
feature_irs = []
foreach f : features
  m = 'manifest/features/' + f + '.manifest'
  feature_irs += custom_target('ir-' + f,
    output: 'UAPI-' + f + '.json',
    input: [m, kernel_cc, syscalls_h],
    command: [extract, '--kernel', kernel, '--kbuild', kernel_dir, '--tbl', '@INPUT2@', '--rev', rev,
              '--config', 'allyesconfig', '--manifest', '@INPUT0@', '--manifest-sha256', fs.hash(m, 'sha256'),
              '--out', '@OUTPUT@'],
  )
endforeach

# 3. src/merge: la base y las features juntadas en un solo IR. Sin la disponibilidad es build/UAPI.merged.json.
merge_args = []
foreach i : range(features.length())
  merge_args += features[i] + '=@INPUT' + (i + 1).to_string() + '@'
endforeach
ir_merged = custom_target('ir-merged',
  output: disponibilidad ? 'UAPI.sin-desde.json' : 'UAPI.merged.json',
  input: [ir_base] + feature_irs,
  command: [merge, '@INPUT0@', '@OUTPUT@'] + merge_args,
  build_by_default: true,
)

# 4. src/since: desde qué versión del kernel existe cada syscall, constante e ioctl del IR (el campo `desde`), en
# build/UAPI.merged.json: lo que publica el generador. La historia del kernel (un commit por release, sin blobs, del
# espejo de GitHub) queda en build/linux-historia: la primera vez baja ~90 MiB; después sólo lo que falte.
if disponibilidad
  ir = custom_target('ir',
    output: 'UAPI.merged.json',
    input: ir_merged,
    command: [since, '@INPUT@', '@OUTPUT@', '--history', meson.current_build_dir() / 'linux-historia'],
    build_by_default: true,
  )
else
  ir = ir_merged
endif

endif
