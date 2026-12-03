//! La tabla de syscalls de x86_64 del kernel (`syscall_64.tbl`): `<número> <abi> <nombre> [<entrada>]`.

use std::collections::HashSet;

/// Dónde está la tabla, de la más nueva a la más vieja: en v4.2 pasó de arch/x86/syscalls a arch/x86/entry/syscalls.
pub const PATHS: [&str; 2] = [
    "arch/x86/entry/syscalls/syscall_64.tbl",
    "arch/x86/syscalls/syscall_64.tbl",
];

/// Los nombres de las syscalls de 64 bits (abi `common` o `64`; las `x32` no son de x86_64).
pub fn syscalls_64(text: &str) -> HashSet<String> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split('#').next()?.split_whitespace();
            let (_nr, abi, name) = (w.next()?, w.next()?, w.next()?);
            matches!(abi, "common" | "64").then(|| name.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_las_de_64_bits() {
        let t = "# comentario\n0\tcommon\tread\t\t\tsys_read\n\n334\tcommon\trseq\tsys_rseq\n\
                 15\t64\trt_sigreturn\tsys_rt_sigreturn/ptregs\n512\tx32\trt_sigaction\tcompat_sys_rt_sigaction\n\
                 435\tcommon\tclone3 # comentario\n";
        let s = syscalls_64(t);
        let mut v: Vec<_> = s.iter().map(String::as_str).collect();
        v.sort();
        assert_eq!(v, ["clone3", "read", "rseq", "rt_sigreturn"]);
    }
}
