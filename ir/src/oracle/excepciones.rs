//! El archivo de excepciones: las diferencias entre el IR y los headers de la UAPI que se conocen y se aceptan.
//!
//! Una por línea, con su porqué (`#` comenta, las líneas en blanco se ignoran):
//!
//! ```text
//! MODOS TIPO NOMBRE -- porqué
//! c23,c++17,c++23 const SNDRV_PCM_FORMAT_S16 -- sólo existe bajo SNDRV_LITTLE_ENDIAN
//! * field input_event.__sec -- el header instalado tiene `struct timeval time`
//! ```
//!
//! `MODOS` es `*` o una lista de `c23`, `c++17` y `c++23`; `TIPO NOMBRE` es el id de un ítem (`const`, `ioctl`,
//! `syscall`, `type` o `field TAG.CAMPO`). Un ítem excepcionado tiene que fallar: si pasa, la excepción sobra y es un
//! error (para que no queden excepciones viejas).
use std::collections::BTreeMap;

pub const MODES: [&str; 3] = ["c23", "c++17", "c++23"];
const KINDS: [&str; 5] = ["const", "ioctl", "syscall", "type", "field"];

#[derive(Debug, PartialEq, Eq)]
pub struct Exception {
    pub modes: Vec<String>,
    pub why: String,
    pub line: usize,
}

/// Id del ítem (`const NOMBRE`) → su excepción.
pub type Exceptions = BTreeMap<String, Exception>;

pub fn parse(src: &str) -> Result<Exceptions, String> {
    let mut out = Exceptions::new();
    for (n, raw) in src.lines().enumerate() {
        let n = n + 1;
        let l = raw.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let err = |m: &str| format!("excepciones, línea {n}: {m}: '{l}'");
        let (head, why) = l.split_once(" -- ").ok_or_else(|| err("falta ' -- porqué'"))?;
        let why = why.trim();
        if why.is_empty() {
            return Err(err("el porqué está vacío"));
        }
        let w: Vec<&str> = head.split_whitespace().collect();
        let [modes, kind, name] = w[..] else {
            return Err(err("se esperaba 'MODOS TIPO NOMBRE'"));
        };
        if !KINDS.contains(&kind) {
            return Err(err(&format!("tipo desconocido (los hay: {})", KINDS.join(", "))));
        }
        let modes: Vec<String> = if modes == "*" {
            MODES.iter().map(|m| m.to_string()).collect()
        } else {
            modes.split(',').map(str::to_string).collect()
        };
        if let Some(m) = modes.iter().find(|m| !MODES.contains(&m.as_str())) {
            return Err(err(&format!("modo desconocido '{m}' (los hay: {})", MODES.join(", "))));
        }
        let id = format!("{kind} {name}");
        if let Some(prev) = out.get(&id) {
            return Err(err(&format!("'{id}' ya está en la línea {}", prev.line)));
        }
        out.insert(
            id,
            Exception {
                modes,
                why: why.to_string(),
                line: n,
            },
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_modos_tipo_nombre_y_porque() {
        let e = parse("# c\n\nc23,c++17 const A -- porque sí\n* field t.f -- otro porqué\n").unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e["const A"].modes, ["c23", "c++17"]);
        assert_eq!(e["const A"].why, "porque sí");
        assert_eq!(e["field t.f"].modes, MODES);
        assert_eq!(e["field t.f"].line, 4);
    }

    #[test]
    fn rechaza_lo_mal_formado() {
        assert!(parse("* const A").unwrap_err().contains("falta ' -- porqué'"));
        assert!(parse("* const A --  ").unwrap_err().contains("falta"));
        assert!(parse("* const -- x").unwrap_err().contains("MODOS TIPO NOMBRE"));
        assert!(parse("* cosa A -- x").unwrap_err().contains("tipo desconocido"));
        assert!(parse("c11 const A -- x").unwrap_err().contains("modo desconocido"));
        assert!(
            parse("* const A -- x\n* const A -- y")
                .unwrap_err()
                .contains("ya está en la línea 1")
        );
    }
}
