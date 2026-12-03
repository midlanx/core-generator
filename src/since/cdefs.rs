//! Las definiciones de un header de C, leídas como texto: los `#define` y los enumeradores de los `enum`. No es un
//! preprocesador: no evalúa `#if` ni expande macros. Alcanza para saber si un nombre está definido en un archivo y con
//! qué texto (el cuerpo normalizado), que es lo que hace falta para comparar dos versiones del kernel.

use std::collections::HashMap;

/// Nombre → los cuerpos con que se define en el archivo (normalizados: sin comentarios ni espacios). Un nombre puede
/// definirse más de una vez (en ramas distintas de un `#if`).
pub type Defs = HashMap<String, Vec<String>>;

/// El texto sin comentarios: cada comentario queda como un espacio, más los saltos de línea que tenía (así las líneas
/// de las directivas no se juntan). Respeta las comillas: `'/'` o `"//"` no abren un comentario.
pub fn strip_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'*') => {
                out.push(b' ');
                i += 2;
                while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                    if b[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
                i += 2;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                out.push(b' ');
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            q @ (b'\'' | b'"') => {
                out.push(q);
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        out.push(b[i]);
                        i += 1;
                    }
                    out.push(b[i]);
                    i += 1;
                }
                if i < b.len() && b[i] == q {
                    out.push(q);
                    i += 1;
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    // Sólo se cortó en bytes ASCII ('/', '*', comillas): lo que queda sigue siendo UTF-8 válido.
    String::from_utf8(out).unwrap_or_default()
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Las definiciones de `text` cuyos nombres acepta `wanted`.
pub fn definitions(text: &str, wanted: impl Fn(&str) -> bool) -> Defs {
    let mut defs = Defs::new();
    let mut add = |name: &str, body: String| {
        if wanted(name) {
            let v = defs.entry(name.to_string()).or_default();
            if !v.contains(&body) {
                v.push(body);
            }
        }
    };
    // Las líneas lógicas: sin comentarios y con las continuaciones (`\` al final) juntadas.
    let text = strip_comments(text).replace("\\\r\n", " ").replace("\\\n", " ");
    let mut code = String::with_capacity(text.len());
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(d) = t.strip_prefix('#') {
            if let Some((name, body)) = define(d) {
                add(name, body);
            }
            code.push('\n'); // las directivas no son parte de un enum
        } else {
            code.push_str(line);
            code.push('\n');
        }
    }
    for (name, value) in enumerators(&code) {
        add(name, format!("enum={}", normalize(value)));
    }
    defs
}

/// `define NOMBRE cuerpo` (lo que sigue al `#`): el nombre y el cuerpo normalizado, con los parámetros si es una macro
/// con argumentos (`(a,b)cuerpo`).
fn define(d: &str) -> Option<(&str, String)> {
    let rest = d.trim_start().strip_prefix("define")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    let b = rest.as_bytes();
    if b.is_empty() || !is_ident_start(b[0]) {
        return None;
    }
    let end = b.iter().position(|c| !is_ident(*c)).unwrap_or(b.len());
    Some((&rest[..end], normalize(&rest[end..])))
}

/// Los enumeradores de los `enum { … }` de `code` (sin directivas ni comentarios): nombre y valor (vacío si no tiene).
fn enumerators(code: &str) -> Vec<(&str, &str)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = code[i..].find("enum") {
        let at = i + off;
        i = at + 4;
        let before_ok = at == 0 || !is_ident(b[at - 1]);
        let after_ok = i >= b.len() || !is_ident(b[i]);
        if !before_ok || !after_ok {
            continue;
        }
        // `enum [tag] {`: si antes de la llave hay un `;`, `)` o `,` es un uso del tipo, no una definición.
        let Some(open) = code[i..].find(['{', ';', ')', ',']) else {
            break;
        };
        if b[i + open] != b'{' {
            continue;
        }
        let start = i + open + 1;
        let mut depth = 0i32;
        let mut end = start;
        let mut member = start;
        while end < b.len() {
            match b[end] {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b'}' if depth == 0 => break,
                b'}' => depth -= 1,
                b',' if depth == 0 => {
                    out.extend(enumerator(&code[member..end]));
                    member = end + 1;
                }
                _ => {}
            }
            end += 1;
        }
        out.extend(enumerator(&code[member..end.min(b.len())]));
        i = end;
    }
    out
}

fn enumerator(m: &str) -> Option<(&str, &str)> {
    let m = m.trim();
    let b = m.as_bytes();
    if b.is_empty() || !is_ident_start(b[0]) {
        return None;
    }
    let end = b.iter().position(|c| !is_ident(*c)).unwrap_or(b.len());
    let rest = m[end..].trim_start();
    if rest.is_empty() {
        return Some((&m[..end], ""));
    }
    let value = rest.strip_prefix('=')?;
    (!value.starts_with('=')).then_some((&m[..end], value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Defs {
        definitions(text, |_| true)
    }

    #[test]
    fn comentarios_fuera_y_comillas_respetadas() {
        assert_eq!(strip_comments("a /* x */ b // y\nc"), "a   b  \nc");
        assert_eq!(strip_comments("/* uno\ndos */x"), " \nx");
        assert_eq!(strip_comments("'/' \"//no\" '\\''"), "'/' \"//no\" '\\''");
    }

    #[test]
    fn defines_con_su_cuerpo_normalizado() {
        let d = all("#define A 1\n  #  define B (1 << 3) /* comentario */\n#define F(x, y) ((x) + \\\n (y))\n");
        assert_eq!(d["A"], ["1"]);
        assert_eq!(d["B"], ["(1<<3)"]);
        assert_eq!(d["F"], ["(x,y)((x)+(y))"]);
    }

    #[test]
    fn un_nombre_en_un_comentario_no_es_una_definicion() {
        let d = all("/* #define MADV_FREE 8 */\n// #define X 1\n#undef Y\n#ifdef Z\n#endif\n");
        assert!(d.is_empty(), "{d:?}");
    }

    #[test]
    fn el_mismo_nombre_en_dos_ramas() {
        let d = all("#ifdef A\n#define X 1\n#else\n#define X 2\n#endif\n#define X 2\n");
        assert_eq!(d["X"], ["1", "2"]);
    }

    #[test]
    fn enumeradores_con_y_sin_valor() {
        let src = "enum io_uring_op {\n\tIORING_OP_NOP,\n\tIORING_OP_READV = 1, /* x */\n#ifdef Y\n\tIORING_OP_Z,\n#endif\n\
                   \tIORING_OP_F = F(1, 2),\n\tIORING_OP_LAST\n};\n";
        let d = all(src);
        assert_eq!(d["IORING_OP_NOP"], ["enum="]);
        assert_eq!(d["IORING_OP_READV"], ["enum=1"]);
        assert_eq!(d["IORING_OP_Z"], ["enum="]);
        assert_eq!(d["IORING_OP_F"], ["enum=F(1,2)"]);
        assert_eq!(d["IORING_OP_LAST"], ["enum="]);
    }

    #[test]
    fn un_uso_del_tipo_no_es_un_enum() {
        let d = all("int f(enum x a, int b);\nstruct s { enum y v; };\nenum { A = 1, B };\n");
        assert_eq!(d.len(), 2, "{d:?}");
        assert_eq!(d["A"], ["enum=1"]);
        assert_eq!(d["B"], ["enum="]);
    }

    #[test]
    fn solo_los_nombres_pedidos() {
        let d = definitions("#define A 1\n#define B 2\nenum { C, D };\n", |n| n == "B" || n == "D");
        assert_eq!(d.len(), 2);
        assert!(d.contains_key("B") && d.contains_key("D"));
    }
}
