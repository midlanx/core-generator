# Las pruebas de midland-uapi (meson test), con el kernel: las de Rust corren con cargo en su paquete (hello,
# disponible), que consume el crate generado (<builddir>/midland-uapi/crate) y compila para el target propio; la
# comparación con clang corre sobre el kernel solo: el lado C con nolibc (tools/include/nolibc del kernel fijado) y el
# lado Rust con el crate, sin libc.
#
# cargo corre con -C /, para no ver el [patch] de un árbol de desarrollo. Por eso el target propio va explícito (no se
# lee el .cargo/config.toml del paquete).
#
# hello y disponible corren con --locked contra su Cargo.lock commiteado, que fija la versión del crate generado: el PR
# que sube VERSION regenera esos locks (cargo update -p midland-uapi); si no, el CI falla.
target_json = meson.project_source_root() / 'midland-uapi/targets/x86_64-unknown-linux-midland.json'
sin_arbol = ['-Z', 'unstable-options', '-Z', 'json-target-spec', '-Z', 'build-std=core', '-C', '/']
propio = ['--release', '--quiet', '--locked', '--target', target_json]
tests_src = meson.current_source_dir()

test('hello', cargo,
  args: sin_arbol + ['run'] + propio +
        ['--manifest-path', tests_src / 'hello/Cargo.toml', '--target-dir', meson.current_build_dir() / 'hello'],
  env: rust_env, depends: crate, timeout: 600, suite: 'midland-uapi')
# Usar un fd después de entregarlo a close no compila (E0382). Falla al compilar por eso: el resto de la prueba hello
# compila igual con y sin esta feature.
test('hello sin usar un fd cerrado', cargo,
  args: sin_arbol + ['build'] + propio +
        ['--features', 'compile_fail_demo', '--manifest-path', tests_src / 'hello/Cargo.toml',
         '--target-dir', meson.current_build_dir() / 'hello'],
  env: rust_env, depends: crate, should_fail: true, timeout: 600, suite: 'midland-uapi')
test('disponible', cargo,
  args: sin_arbol + ['run'] + propio +
        ['--manifest-path', tests_src / 'disponible/Cargo.toml', '--target-dir', meson.current_build_dir() / 'disponible'],
  env: rust_env, depends: crate, timeout: 600, suite: 'midland-uapi')

# La comparación con clang: cada constante e ioctl del crate contra lo que da clang con la macro de C, en la base y en
# cada feature.
clang = find_program('clang')
nolibc = kernel / 'tools/include/nolibc'
c_flags = ['-std=c23', '-O2', '-static', '-nostdlib', '-nostdlibinc', '-fno-stack-protector', '-fuse-ld=lld',
           '-I' + nolibc, '-I@INPUT1@/include', '-include', 'nolibc.h']
foreach v : ['base'] + features
  gen = custom_target('comparacion-' + v,
    output: 'comparacion-' + v,
    input: [ir, crate],
    command: [uapi_bins[1], '@INPUT0@', '@OUTPUT@', '@INPUT1@'] + (v == 'base' ? [] : ['--feature', v]),
  )
  c_exe = custom_target('clang-c-' + v,
    output: 'clang-c-' + v,
    input: [gen, kernel_headers],
    command: [clang] + c_flags + (v == 'audio' ? ['-DSNDRV_LITTLE_ENDIAN'] : []) + ['@INPUT0@/clang.c', '-o', '@OUTPUT@'],
  )
  rs_lib = custom_target('clang-rs-lib-' + v,
    output: 'libcomparacion_' + v + '.a',
    input: gen,
    command: [cargo] + sin_arbol + ['-Z', 'build-std-features=compiler-builtins-mem', 'build', '--release', '--quiet',
              '--manifest-path', meson.current_build_dir() / 'comparacion-' + v / 'rust/Cargo.toml', '--target', target_json,
              '--target-dir', meson.current_build_dir() / 'cargo-' + v, '--artifact-dir', meson.current_build_dir()],
    env: rust_env,
    build_always_stale: true,
  )
  rs_exe = custom_target('clang-rs-' + v,
    output: 'clang-rs-' + v,
    input: [files('arranque.c'), kernel_headers, rs_lib],
    command: [clang] + c_flags + ['@INPUT0@', '@INPUT2@', '-o', '@OUTPUT@'],
  )
  test('clang ' + v, uapi_bins[1], args: ['--comparar', c_exe, rs_exe], depends: [c_exe, rs_exe], suite: 'midland-uapi')
endforeach

# La regla dura de Rust: ninguna libc, ni transitiva (deny.toml), en los paquetes de midland-uapi. Si cargo-deny no está
# (el smoke del CI no lo instala), no se registra: el job cargo-deny-sin-libc del CI lo corre aparte.
cargo_deny = find_program('cargo-deny', required: false)
if cargo_deny.found()
  foreach m : ['midland-uapi/tests/hello/Cargo.toml', 'midland-uapi/tests/disponible/Cargo.toml']
    test('sin libc ' + m.replace('/', ' '), cargo_deny,
      args: ['--manifest-path', meson.project_source_root() / m, '--config', meson.project_source_root() / 'deny.toml',
             '--offline', 'check', 'bans'],
      workdir: '/', env: rust_env, suite: 'midland-uapi')
  endforeach
endif
