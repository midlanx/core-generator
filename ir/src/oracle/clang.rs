//! Compila el TU con clang y dice qué ítems fallaron.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Un modo de compilación: `c23`, `c++17`, `c++23`.
pub fn mode_args(mode: &str) -> Result<[&'static str; 3], String> {
    match mode {
        "c23" => Ok(["-x", "c", "-std=c23"]),
        "c++17" => Ok(["-x", "c++", "-std=c++17"]),
        "c++23" => Ok(["-x", "c++", "-std=c++23"]),
        _ => Err(format!("modo desconocido '{mode}' (c23, c++17, c++23)")),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Los ids de los ítems con algún error en su línea.
    pub failed: BTreeSet<String>,
    /// Los errores que no son de una línea de aserción: un header que no compila, un include que no está.
    pub other: Vec<String>,
    /// Los mensajes de los errores de las aserciones, por id (para mostrarlos).
    pub messages: BTreeMap<String, String>,
}

/// `ARCHIVO:LINEA:COL: error: mensaje` (o `fatal error`) → (archivo, línea, mensaje). Las notas y los avisos no.
fn parse_error(l: &str) -> Option<(&str, usize, &str)> {
    let (rest, msg) = l.split_once(": error: ").or_else(|| l.split_once(": fatal error: "))?;
    let mut it = rest.rsplitn(3, ':');
    let _col: usize = it.next()?.parse().ok()?;
    let line: usize = it.next()?.parse().ok()?;
    Some((it.next()?, line, msg))
}

/// Lee la salida de error de clang: cada error del TU, en la línea de una aserción, es de su ítem.
pub fn parse_stderr(stderr: &str, tu: &Path, lines: &BTreeMap<usize, String>) -> Outcome {
    let mut o = Outcome::default();
    for l in stderr.lines() {
        let Some((file, line, msg)) = parse_error(l) else {
            continue;
        };
        match lines.get(&line) {
            Some(id) if Path::new(file) == tu => {
                o.failed.insert(id.clone());
                o.messages.entry(id.clone()).or_insert_with(|| msg.to_string());
            }
            _ => o.other.push(l.to_string()),
        }
    }
    o
}

pub fn run(
    clang: &str,
    mode: &str,
    include: &Path,
    stubs: &Path,
    tu: &Path,
    lines: &BTreeMap<usize, String>,
) -> Result<Outcome, String> {
    let out = Command::new(clang)
        .args([
            "--target=x86_64-unknown-linux-gnu",
            "-fsyntax-only",
            "-nostdlibinc",
            "-w",
            "-ferror-limit=0",
        ])
        .args(mode_args(mode)?)
        .arg("-isystem")
        .arg(include)
        .arg("-isystem")
        .arg(stubs)
        .arg(tu)
        .output()
        .map_err(|e| format!("no pude correr {clang}: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let o = parse_stderr(&stderr, tu, lines);
    if !out.status.success() && o.failed.is_empty() && o.other.is_empty() {
        return Err(format!("{clang} falló sin un error que entienda:\n{stderr}"));
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> BTreeMap<usize, String> {
        BTreeMap::from([(5, "const A".to_string()), (6, "field t.f".to_string())])
    }

    #[test]
    fn un_error_en_la_linea_de_una_asercion_es_de_su_item() {
        let s = "/x/tu.c:5:1: error: static assertion failed due to requirement 'x': const A: valor\n\
                 /x/tu.c:5:1: note: expression evaluates to '1 == 2'\n\
                 /x/tu.c:6:20: error: no member named 'f' in 'struct t'\n";
        let o = parse_stderr(s, Path::new("/x/tu.c"), &lines());
        assert_eq!(
            o.failed,
            BTreeSet::from(["const A".to_string(), "field t.f".to_string()])
        );
        assert!(o.other.is_empty());
        assert!(o.messages["const A"].contains("static assertion failed"));
    }

    #[test]
    fn un_error_fuera_de_las_aserciones_no_es_de_ningun_item() {
        let s = "/i/linux/x.h:9:3: error: unknown type name 'foo'\n/x/tu.c:2:10: fatal error: 'a.h' file not found\n\
                 /x/tu.c:99:1: error: raro\n";
        let o = parse_stderr(s, Path::new("/x/tu.c"), &lines());
        assert!(o.failed.is_empty());
        assert_eq!(o.other.len(), 3);
    }

    #[test]
    fn los_avisos_y_las_notas_no_cuentan() {
        let s = "/x/tu.c:5:1: warning: algo\n/x/tu.c:5:1: note: algo\n1 warning generated.\n";
        assert_eq!(parse_stderr(s, Path::new("/x/tu.c"), &lines()), Outcome::default());
    }

    #[test]
    fn los_modos() {
        assert_eq!(mode_args("c++17").unwrap(), ["-x", "c++", "-std=c++17"]);
        assert!(mode_args("c11").is_err());
    }
}
