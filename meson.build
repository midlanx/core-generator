# core/generator: lee el kernel fijado (el submódulo linux) según los manifiestos (manifest/) y emite el IR, que
# consumen los backends (el primero, core/uapi: el crate midland-uapi). Sólo se procesa lo que piden los manifiestos.
#
#   git submodule update --init --checkout --depth 1 linux   # el kernel fijado
#   CC=clang meson setup build && meson compile -C build     # el IR: build/UAPI.merged.json
#   meson test -C build                                      # las pruebas del frontend
#
# Cada paso corre la herramienta propia: make (kbuild) configura el kernel y compila los .c que nombran los
# manifiestos; el frontend (frontend/, C23 con libclang) lee el kernel y emite un IR por manifiesto; cargo compila
# tools/ (Rust), y midland-ir-merge junta la base y las features en un solo IR, cada ítem con su gate.
project('midland-generator', 'c',
  version: files('VERSION'),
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
  error_message: 'falta el kernel fijado en linux/: git submodule update --init --checkout --depth 1 linux').allowed()

subdir('frontend')

# tools/ (Rust) con cargo, en su propio target/ dentro del builddir. cargo corre con -C / para no ver el [patch] del árbol
# ~/midland2 (escribiría [[patch.unused]] en el Cargo.lock); desde / rustup no encuentra el rust-toolchain.toml, así
# que el toolchain fijado va explícito.
cargo = find_program('cargo')
toolchain = ''
foreach l : fs.read('rust-toolchain.toml').split('\n')
  if l.startswith('channel')
    toolchain = l.split('"')[1]
  endif
endforeach
rust_env = {'RUSTC_BOOTSTRAP': '1', 'RUSTUP_TOOLCHAIN': toolchain}
subdir('tools')

# Los manifiestos: la base y una feature por manifiesto.
base = 'manifest/base.manifest'
features = ['audio', 'senales', 'wayland']

# Los .c del kernel que nombran los manifiestos (`src` y `tu`): el frontend los lee con las banderas reales de kbuild.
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

# 2. El frontend sobre el kernel: un IR (JSON) por manifiesto.
ir_base = custom_target('ir-base',
  output: 'UAPI.json',
  input: [base, kernel_cc, syscalls_h],
  command: [frontend, '--kernel', kernel, '--kbuild', kernel_dir, '--tbl', '@INPUT2@', '--rev', rev,
            '--config', 'allyesconfig', '--manifest', '@INPUT0@', '--manifest-sha256', fs.hash(base, 'sha256'),
            '--out', '@OUTPUT@'],
)
feature_irs = []
foreach f : features
  m = 'manifest/features/' + f + '.manifest'
  feature_irs += custom_target('ir-' + f,
    output: 'UAPI-' + f + '.json',
    input: [m, kernel_cc, syscalls_h],
    command: [frontend, '--kernel', kernel, '--kbuild', kernel_dir, '--tbl', '@INPUT2@', '--rev', rev,
              '--config', 'allyesconfig', '--manifest', '@INPUT0@', '--manifest-sha256', fs.hash(m, 'sha256'),
              '--out', '@OUTPUT@'],
  )
endforeach

# 3. La base y las features juntadas en un solo IR: build/UAPI.merged.json, lo que publica el generador.
merge_args = []
foreach i : range(features.length())
  merge_args += features[i] + '=@INPUT' + (i + 1).to_string() + '@'
endforeach
ir = custom_target('ir',
  output: 'UAPI.merged.json',
  input: [ir_base] + feature_irs,
  command: [tools_bins[0], '@INPUT0@', '@OUTPUT@'] + merge_args,
  build_by_default: true,
)
endif
