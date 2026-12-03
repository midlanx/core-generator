# tools/ (Rust), herramientas internas: midland-ir-merge y midland-ir-clang, compilados por cargo en su propio target/ dentro del builddir.
tools_bins = custom_target('tools-bins',
  output: ['midland-ir-merge', 'midland-ir-clang'],
  input: [meson.project_source_root() / 'Cargo.toml', meson.project_source_root() / 'Cargo.lock'],
  command: [cargo, '-Z', 'unstable-options', '-C', '/', 'build', '--release', '--quiet', '--locked',
            '--manifest-path', meson.project_source_root() / 'Cargo.toml', '-p', 'midland-gen-tools',
            '--target-dir', meson.current_build_dir() / 'cargo', '--artifact-dir', meson.current_build_dir()],
  env: rust_env,
  build_always_stale: true,
)
