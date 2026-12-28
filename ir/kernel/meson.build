# El kernel leído configurado y compilado fuera del árbol (O=), sólo los .c que nombran los manifiestos: el
# generador (src/extract) los lee con las mismas banderas con que kbuild los compila. Todo lo hace kbuild (make) y sus scripts.
kernel_dir = meson.current_build_dir()
# HEAD changes with every new release: everything read from the kernel is rebuilt.
kernel_head = run_command('git', '-C', kernel, 'rev-parse', '--absolute-git-dir', check: true).stdout().strip() / 'HEAD'
kconfig = custom_target('kernel-config',
  output: '.config',
  input: 'kernel.config',
  depend_files: kernel_head,
  command: [make, '-s', '-C', kernel, 'O=' + kernel_dir, 'LLVM=1', 'KCONFIG_ALLCONFIG=@INPUT@', 'allyesconfig'],
)
kernel_objs = custom_target('kernel-objs',
  output: 'objs.log',
  depends: kconfig,
  capture: true,
  command: [make, '-s', '-C', kernel, 'O=' + kernel_dir, 'LLVM=1', '-j' + nproc] + objs,
)
kernel_cc = custom_target('kernel-compile-commands',
  output: 'compile_commands.json',
  input: kernel_objs,
  # objs.log keeps its mtime when its content does not change, so it cannot tell that a manifest added files.
  depend_files: [kernel_head] + manifest_files,
  command: [python, kernel / 'scripts/clang-tools/gen_compile_commands.py', '-d', kernel_dir, '-o', '@OUTPUT@'],
)
syscalls_h = custom_target('syscall_64_tbl.h',
  output: 'syscall_64_tbl.h',
  depend_files: kernel_head,
  command: [sh, kernel / 'scripts/syscalltbl.sh', '--abis', 'common,64',
            kernel / 'arch/x86/entry/syscalls/syscall_64.tbl', '@OUTPUT@'],
)
# Los headers de la UAPI instalados por kbuild (headers_install): los usa la comparación con clang (src/oracle). Se instalan de
# cero (kernel/headers-install.sh borra headers/ antes: headers_install usa rsync sin --delete) y dependen del commit del
# kernel leído: cambiar ir/linux (HEAD de su gitdir) los vuelve a instalar.
# Van después de kernel-objs, nunca a la vez: allyesconfig prende CONFIG_HEADERS_INSTALL, así que el `prepare` de
# kernel-objs también arma usr/include en el mismo O=, y dos make juntos se pisan los .h.tmp ("unifdef: can't open").
kernel_headers = custom_target('kernel-headers',
  output: 'headers',
  depends: [kconfig, kernel_objs],
  depend_files: kernel_head,
  command: [find_program('bash'), files('headers-install.sh'), kernel, kernel_dir, kernel_dir / 'headers'],
)
# Los mismos headers en un tarball reproducible (kernel/headers-tar.sh): UAPI.headers.tar.zst, lo que se publica al lado
# del IR. La fecha de cada archivo es la del commit del kernel leído.
headers_tar = custom_target('headers-tar',
  output: 'UAPI.headers.tar.zst',
  input: kernel_headers,
  depend_files: kernel_head,
  command: [find_program('bash'), files('headers-tar.sh'), '@INPUT@', kernel, '@OUTPUT@'],
  build_by_default: true,
)
