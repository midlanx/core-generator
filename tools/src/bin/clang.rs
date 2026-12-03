//! midland-ir-clang — el IR contra clang: cada constante, ioctl y layout del IR, verificado por clang sobre los headers
//! de la UAPI instalados (`make headers_install`). Si clang no da lo mismo, el generador miente.
//!
//! uso: midland-ir-clang UAPI.json HEADERS SALIDA.c
//!
//! Escribe SALIDA.c con un `_Static_assert` por cada valor del IR y lo compila con `$CLANG` (o `clang`) con
//! `-fsyntax-only -I HEADERS/include`: sin libc y sin correr nada, y clang reporta todas las aserciones que fallan.
//! - **Constantes:** el valor y el tamaño (`sizeof`) de la macro o del enumerador.
//! - **Ioctls:** el número, codificado desde `dir`, `type`, `nr` y `size` del IR como lo hace `_IOC`. Los que tienen
//!   parámetros (`EVIOCGNAME(len)`), con tres juegos de argumentos.
//! - **Tipos:** `sizeof` y `_Alignof` de cada struct/union, y el offset y el tamaño de cada campo. Los anónimos no
//!   tienen nombre en C: se alcanzan por el camino desde un tipo con nombre. Los campos de bits no se pueden pasar a
//!   `offsetof`: quedan cubiertos por el tamaño del tipo y por el offset de los otros campos.
//!
//! Lo que el IR tiene y los headers instalados no (una macro bajo `#ifdef __KERNEL__`, un tipo de un header que no es
//! UAPI, como `sigset_t` de arch/x86/include/asm/signal.h) se cuenta y se reporta: no es un error.
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::{env, fs, process::ExitCode};

/// Los tres juegos de argumentos de las macros con parámetros: ceros, 1,2,3… y 5,17,29…
/// Chicos, para que `nr` entre en 8 bits y `size` en 14.
fn arg_sets(n: usize) -> [Vec<u64>; 3] {
    [
        vec![0; n],
        (1..=n as u64).collect(),
        (0..n as u64).map(|k| 5 + 12 * k).collect(),
    ]
}

/// `include/uapi/linux/x.h` → `linux/x.h`; `arch/x86/include/uapi/asm/x.h` → `asm/x.h`
/// (headers_install deja los de la arquitectura en el mismo árbol). None si no es un header de la UAPI.
fn include_of(header: &str) -> Option<&str> {
    header
        .strip_prefix("include/uapi/")
        .or_else(|| header.strip_prefix("arch/x86/include/uapi/"))
}

/// Una parte del número de un ioctl, evaluada en 64 bits sin signo como lo hace el frontend: `{"int": N}`,
/// `{"param": "nombre"}`, `{"op": "-", "a": …}` o `{"op": "+", "l": …, "r": …}`.
fn part(v: &Value, params: &[&str], args: &[u64]) -> Result<u64, String> {
    if let Some(n) = v["int"].as_u64() {
        return Ok(n);
    }
    if let Some(n) = v["int"].as_i64() {
        return Ok(n as u64);
    }
    if let Some(p) = v["param"].as_str() {
        return params
            .iter()
            .position(|x| *x == p)
            .and_then(|i| args.get(i).copied())
            .ok_or_else(|| format!("el parámetro `{p}` no está en {params:?} o le falta el argumento"));
    }
    let op = v["op"]
        .as_str()
        .ok_or_else(|| format!("parte de ioctl inválida: {v}"))?;
    if !v["a"].is_null() {
        let a = part(&v["a"], params, args)?;
        return match op {
            "-" => Ok(a.wrapping_neg()),
            "+" => Ok(a),
            "~" => Ok(!a),
            "!" => Ok(u64::from(a == 0)),
            _ => Err(format!("operador unario desconocido `{op}`: {v}")),
        };
    }
    let (l, r) = (part(&v["l"], params, args)?, part(&v["r"], params, args)?);
    let shift = |r: u64| {
        u32::try_from(r)
            .ok()
            .filter(|r| *r < 64)
            .ok_or_else(|| format!("desplazamiento {r}: {v}"))
    };
    match op {
        "+" => Ok(l.wrapping_add(r)),
        "-" => Ok(l.wrapping_sub(r)),
        "*" => Ok(l.wrapping_mul(r)),
        "/" => l.checked_div(r).ok_or_else(|| format!("división por cero: {v}")),
        "%" => l.checked_rem(r).ok_or_else(|| format!("división por cero: {v}")),
        "<<" => Ok(l << shift(r)?),
        ">>" => Ok(l >> shift(r)?),
        "&" => Ok(l & r),
        "|" => Ok(l | r),
        "^" => Ok(l ^ r),
        _ => Err(format!("operador binario desconocido `{op}`: {v}")),
    }
}

/// El número de un ioctl como lo arma `_IOC(dir, type, nr, size)` en x86: dir en los bits 30-31, size en 16-29,
/// type en 8-15 y nr en 0-7.
fn ioctl_number(io: &Value, args: &[u64]) -> Result<u64, String> {
    let params: Vec<&str> = io["params"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let [dir, ty, nr, size] = ["dir", "type", "nr", "size"].map(|k| part(&io[k], &params, args));
    let (dir, ty, nr, size) = (dir?, ty?, nr?, size?);
    if dir > 3 || ty > 0xff || nr > 0xff || size > 0x3fff {
        return Err(format!("dir {dir}, type {ty}, nr {nr} o size {size} fuera de rango"));
    }
    Ok((dir << 30) | (size << 16) | (ty << 8) | nr)
}

/// El tamaño en bytes que el IR da para un descriptor de tipo, o None si no lo da (un arreglo flexible, `void`).
fn size_of(t: &Value) -> Option<u64> {
    if let Some(s) = t["size"].as_i64() {
        return u64::try_from(s).ok();
    }
    if t["kind"] == "array" {
        let n = u64::try_from(t["count"].as_i64()?).ok()?;
        return Some(n * size_of(&t["elem"])?);
    }
    None
}

/// Un literal entero de C con el valor del IR: sin signo (`ULL`) o con signo (`LL`), según la constante.
fn literal(v: &Value, unsigned: bool) -> Option<String> {
    if unsigned {
        return Some(format!("{}ULL", v.as_u64()?));
    }
    let i = v.as_i64()?;
    Some(if i == i64::MIN {
        "(-9223372036854775807LL - 1)".into()
    } else {
        format!("{i}LL")
    })
}

/// Dónde se alcanza un tipo anónimo: el tipo con nombre desde el que se llega, el camino de miembros (`a.b.` o vacío
/// si el anónimo es un miembro sin nombre: sus campos se ven directo en el padre), el offset en bits de su comienzo y
/// el miembro con nombre que lo contiene, si lo hay (para su `sizeof`).
#[derive(Clone, Debug, PartialEq)]
struct Path {
    root: String,
    prefix: String,
    base_bits: i64,
    member: Option<String>,
}

/// El camino de cada tipo anónimo, desde los tipos con nombre en C: el primero que se encuentra, a lo ancho.
fn anon_paths(types: &[Value]) -> HashMap<String, Path> {
    let by_tag: HashMap<&str, &Value> = types.iter().filter_map(|t| Some((t["tag"].as_str()?, t))).collect();
    let mut paths: HashMap<String, Path> = HashMap::new();
    let mut queue: VecDeque<(&Value, Path)> = types
        .iter()
        .filter_map(|t| {
            let c = t["c"].as_str()?;
            Some((
                t,
                Path {
                    root: c.into(),
                    prefix: String::new(),
                    base_bits: 0,
                    member: None,
                },
            ))
        })
        .collect();
    while let Some((t, at)) = queue.pop_front() {
        for f in t["fields"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            // El anónimo puede ser el tipo del campo o el elemento de un arreglo de él: se alcanza el primero.
            let (ty, index) = if f["type"]["kind"] == "array" {
                (&f["type"]["elem"], "[0]")
            } else {
                (&f["type"], "")
            };
            let Some(tag) = ty["tag"].as_str().filter(|_| ty["kind"] == "record") else {
                continue;
            };
            let Some(sub) = by_tag.get(tag).filter(|s| s["anonymous"] == true) else {
                continue;
            };
            if paths.contains_key(tag) {
                continue;
            }
            let name = f["name"].as_str().unwrap_or("");
            let base_bits = at.base_bits + f["offset_bits"].as_i64().unwrap_or(0);
            let (prefix, member) = if name.is_empty() {
                (at.prefix.clone(), None)
            } else {
                let m = format!("{}{name}{index}", at.prefix);
                (format!("{m}."), Some(m))
            };
            let p = Path {
                root: at.root.clone(),
                prefix,
                base_bits,
                member,
            };
            paths.insert(tag.to_string(), p.clone());
            queue.push_back((sub, p));
        }
    }
    paths
}

/// Lo que verifica clang y lo que no se puede verificar, contado.
#[derive(Default, Debug, PartialEq)]
struct Gen {
    c: String,
    checks: usize,
    /// Ítems que no están en los headers instalados (no son UAPI): se reportan.
    not_uapi: Vec<String>,
}

fn assert(g: &mut Gen, cond: &str, what: &str) {
    g.checks += 1;
    let _ = writeln!(g.c, "_Static_assert({cond}, \"{what}\");");
}

/// El `.c` que verifica el IR. Error si el IR no tiene la forma esperada.
fn generate(ir: &Value) -> Result<Gen, String> {
    let empty = vec![];
    let arr = |k: &str| ir[k].as_array().unwrap_or(&empty);
    let (consts, ioctls, types) = (arr("constants"), arr("ioctls"), arr("types"));
    let name = |v: &Value| {
        v["name"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("ítem sin nombre: {v}"))
    };
    let mut g = Gen::default();

    // Los headers de la UAPI que aparecen en el IR, sin repetir, en orden.
    let mut headers: Vec<&str> = vec![];
    for v in consts.iter().chain(ioctls).chain(types) {
        if let Some(inc) = v["header"].as_str().and_then(include_of)
            && !headers.contains(&inc)
        {
            headers.push(inc);
        }
    }
    g.c.push_str("/* GENERADO por midland-ir-clang. No editar: cada valor del IR, verificado por clang contra los\n");
    g.c.push_str(" * headers de la UAPI instalados (make headers_install). */\n");
    for h in &headers {
        let _ = writeln!(g.c, "#include <{h}>");
    }

    g.c.push_str("\n/* Constantes: el valor y el tamaño. */\n");
    for k in consts {
        let n = name(k)?;
        let v = literal(&k["value"], k["unsigned"] == true)
            .ok_or_else(|| format!("la constante {n} no tiene un valor entero"))?;
        let ty = if k["unsigned"] == true {
            "unsigned long long"
        } else {
            "long long"
        };
        let size = k["size"]
            .as_u64()
            .ok_or_else(|| format!("la constante {n} no tiene tamaño"))?;
        // Un enumerador (el frontend lo registra con el nombre mismo como texto en C) no es una macro: `#ifdef` no lo
        // ve. Va directo: si no existiera, clang no compila.
        let enumerator = k["c"].as_str() == Some(n.as_str());
        if !enumerator {
            let _ = writeln!(g.c, "#ifdef {n}");
        }
        assert(
            &mut g,
            &format!("({ty})({n}) == {v}"),
            &format!("{n} == {}", k["value"]),
        );
        assert(
            &mut g,
            &format!("sizeof({n}) == {size}"),
            &format!("sizeof({n}) == {size}"),
        );
        if !enumerator {
            let _ = writeln!(g.c, "#else\n#pragma message(\"AUSENTE {n}\")\n#endif");
        }
    }

    g.c.push_str("\n/* Ioctls: el número que arma _IOC. */\n");
    for io in ioctls {
        let n = name(io)?;
        let nparams = io["params"].as_array().map_or(0, Vec::len);
        let _ = writeln!(g.c, "#ifdef {n}");
        if nparams == 0 {
            let v = ioctl_number(io, &[]).map_err(|e| format!("ioctl {n}: {e}"))?;
            assert(&mut g, &format!("(unsigned)({n}) == {v}U"), &format!("{n} == {v}"));
        } else {
            for set in arg_sets(nparams) {
                let v = ioctl_number(io, &set).map_err(|e| format!("ioctl {n}: {e}"))?;
                let a = set.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
                assert(
                    &mut g,
                    &format!("(unsigned)({n}({a})) == {v}U"),
                    &format!("{n}({a}) == {v}"),
                );
            }
        }
        let _ = writeln!(g.c, "#else\n#pragma message(\"AUSENTE {n}\")\n#endif");
    }

    g.c.push_str("\n/* Tipos: tamaño, alineación, y offset y tamaño de cada campo. */\n");
    let paths = anon_paths(types);
    for t in types {
        let tag = t["tag"].as_str().ok_or_else(|| format!("tipo sin tag: {t}"))?;
        if t["uapi"] != true {
            g.not_uapi
                .push(format!("{tag} ({})", t["header"].as_str().unwrap_or("?")));
            continue;
        }
        if t["incomplete"] == true {
            continue;
        }
        // Con nombre en C: el tipo mismo. Anónimo: por su camino desde un tipo con nombre.
        let at = match t["c"].as_str() {
            Some(c) => Path {
                root: c.into(),
                prefix: String::new(),
                base_bits: 0,
                member: Some(String::new()),
            },
            None => match paths.get(tag) {
                Some(p) => p.clone(),
                None => {
                    return Err(format!(
                        "el tipo anónimo {tag} no se alcanza desde ningún tipo con nombre"
                    ));
                }
            },
        };
        let root = &at.root;
        let size = t["size"].as_u64().ok_or_else(|| format!("{tag}: sin tamaño"))?;
        match &at.member {
            Some(m) if m.is_empty() => {
                assert(
                    &mut g,
                    &format!("sizeof({root}) == {size}"),
                    &format!("sizeof({root}) == {size}"),
                );
                let align = t["align"].as_u64().ok_or_else(|| format!("{tag}: sin alineación"))?;
                assert(
                    &mut g,
                    &format!("_Alignof({root}) == {align}"),
                    &format!("_Alignof({root}) == {align}"),
                );
            }
            Some(m) => {
                assert(
                    &mut g,
                    &format!("sizeof((({root} *)0)->{m}) == {size}"),
                    &format!("sizeof({root}.{m}) == {size}"),
                );
            }
            None => {}
        }
        for f in t["fields"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let fname = f["name"].as_str().unwrap_or("");
            if fname.is_empty() || !f["bit_width"].is_null() {
                continue;
            }
            let path = format!("{}{fname}", at.prefix);
            let off = at.base_bits
                + f["offset_bits"]
                    .as_i64()
                    .ok_or_else(|| format!("{tag}.{fname}: sin offset"))?;
            assert(
                &mut g,
                &format!("__builtin_offsetof({root}, {path}) * 8 == {off}"),
                &format!("offsetof({root}, {path}) * 8 == {off}"),
            );
            if let Some(s) = size_of(&f["type"]) {
                assert(
                    &mut g,
                    &format!("sizeof((({root} *)0)->{path}) == {s}"),
                    &format!("sizeof({root}.{path}) == {s}"),
                );
            }
        }
    }
    Ok(g)
}

fn die(msg: impl AsRef<str>) -> ! {
    eprintln!("FALLA: {}", msg.as_ref());
    std::process::exit(1);
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let [_, ir_path, headers, out] = args.as_slice() else {
        eprintln!("uso: midland-ir-clang UAPI.json HEADERS SALIDA.c");
        return ExitCode::from(2);
    };
    let ir: Value =
        serde_json::from_str(&fs::read_to_string(ir_path).unwrap_or_else(|e| die(format!("{ir_path}: {e}"))))
            .unwrap_or_else(|e| die(format!("{ir_path}: IR inválido: {e}")));
    if ir["schema"] != "midland-uapi/1" {
        die(format!("{ir_path}: schema del IR no soportado: {}", ir["schema"]));
    }
    let g = generate(&ir).unwrap_or_else(|e| die(format!("{ir_path}: {e}")));
    fs::write(out, &g.c).unwrap_or_else(|e| die(format!("{out}: {e}")));

    let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
    let o = std::process::Command::new(&clang)
        .args(["-fsyntax-only", "-std=c11", "-ferror-limit=0", "-I"])
        .arg(format!("{headers}/include"))
        .arg(out)
        .output()
        .unwrap_or_else(|e| die(format!("{clang}: {e}")));
    let stderr = String::from_utf8_lossy(&o.stderr);
    let absent: Vec<&str> = stderr
        .lines()
        .filter(|l| l.contains("warning: AUSENTE "))
        .filter_map(|l| l.split_once("AUSENTE ").and_then(|(_, n)| n.split_whitespace().next()))
        .collect();
    let failed: Vec<&str> = stderr.lines().filter(|l| l.contains("error:")).collect();
    for n in &g.not_uapi {
        println!("    no es UAPI, sin verificar: {n}");
    }
    if !absent.is_empty() {
        println!(
            "    {} ausentes en los headers instalados: {}",
            absent.len(),
            absent.join(", ")
        );
    }
    if !o.status.success() || !failed.is_empty() {
        for l in failed.iter().take(60) {
            eprintln!("    {l}");
        }
        die(format!("{} errores de clang al verificar el IR ({out})", failed.len()));
    }
    println!(
        "==> el IR coincide con clang: {} aserciones, {} ausentes, {} tipos que no son UAPI",
        g.checks - 2 * absent.len().min(g.checks / 2),
        absent.len(),
        g.not_uapi.len()
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ioctl_como_ioc() {
        // _IOR('R', 0x00, int): dir 2 (read), type 'R' (82), nr 0, size 4.
        let io = json!({"dir": {"int": 2}, "type": {"int": 82}, "nr": {"int": 0}, "size": {"int": 4}, "params": []});
        assert_eq!(ioctl_number(&io, &[]).unwrap(), 0x8004_5200);
        // _IOC(_IOC_READ, 'E', 0x06, len): el tamaño es el parámetro.
        let io = json!({"dir": {"int": 2}, "type": {"int": 69}, "nr": {"int": 6}, "size": {"param": "len"},
                        "params": ["len"]});
        assert_eq!(ioctl_number(&io, &[5]).unwrap(), 0x8005_4506);
        assert!(ioctl_number(&io, &[]).unwrap_err().contains("falta el argumento"));
        assert!(ioctl_number(&io, &[0x4000]).unwrap_err().contains("fuera de rango"));
    }

    #[test]
    fn expresiones_en_las_partes() {
        let p = ["ev"];
        // EVIOCGBIT(ev, len): nr = 0x20 + ev.
        let nr = json!({"l": {"int": 32}, "op": "+", "r": {"param": "ev"}});
        assert_eq!(part(&nr, &p, &[3]).unwrap(), 35);
        assert_eq!(part(&json!({"op": "-", "a": {"int": 1}}), &p, &[0]).unwrap(), u64::MAX);
        assert_eq!(part(&json!({"op": "~", "a": {"int": 0}}), &p, &[0]).unwrap(), u64::MAX);
        assert_eq!(
            part(&json!({"l": {"int": 1}, "op": "<<", "r": {"int": 4}}), &p, &[0]).unwrap(),
            16
        );
        assert_eq!(
            part(&json!({"l": {"int": 7}, "op": "&", "r": {"int": 5}}), &p, &[0]).unwrap(),
            5
        );
        assert!(part(&json!({"l": {"int": 1}, "op": "/", "r": {"int": 0}}), &p, &[0]).is_err());
        assert!(part(&json!({"l": {"int": 1}, "op": "<<", "r": {"int": 64}}), &p, &[0]).is_err());
        assert!(
            part(&json!({"l": {"int": 1}, "op": "?", "r": {"int": 1}}), &p, &[0])
                .unwrap_err()
                .contains("desconocido")
        );
    }

    #[test]
    fn literales() {
        assert_eq!(literal(&json!(4294967295u64), true).unwrap(), "4294967295ULL");
        assert_eq!(literal(&json!(4), false).unwrap(), "4LL");
        assert_eq!(literal(&json!(-1), false).unwrap(), "-1LL");
        assert_eq!(
            literal(&json!(i64::MIN), false).unwrap(),
            "(-9223372036854775807LL - 1)"
        );
        assert!(
            literal(&json!(-1), true).is_none(),
            "una constante sin signo no puede ser negativa"
        );
        assert!(literal(&json!("x"), false).is_none());
    }

    #[test]
    fn tamanos() {
        assert_eq!(size_of(&json!({"kind": "int", "size": 4})), Some(4));
        assert_eq!(
            size_of(&json!({"kind": "array", "count": 3, "elem": {"kind": "int", "size": 8}})),
            Some(24)
        );
        assert_eq!(
            size_of(&json!({"kind": "array", "count": -1, "elem": {"kind": "int", "size": 4}})),
            None
        );
    }

    fn rec(tag: &str, c: Option<&str>, anonymous: bool, fields: Value) -> Value {
        json!({"tag": tag, "c": c, "anonymous": anonymous, "uapi": true, "incomplete": false, "size": 8,
               "align": 4, "header": "include/uapi/linux/x.h", "fields": fields})
    }

    #[test]
    fn caminos_de_los_anonimos() {
        let types = vec![
            rec(
                "s",
                Some("struct s"),
                false,
                json!([
                    {"name": "u", "offset_bits": 32, "bit_width": null,
                     "type": {"kind": "record", "tag": "anon_1", "size": 4}},
                    {"name": "", "offset_bits": 64, "bit_width": null,
                     "type": {"kind": "record", "tag": "anon_2", "size": 4}},
                    {"name": "v", "offset_bits": 96, "bit_width": null,
                     "type": {"kind": "array", "count": 2, "elem": {"kind": "record", "tag": "anon_3", "size": 4}}}
                ]),
            ),
            rec("anon_1", None, true, json!([])),
            rec(
                "anon_2",
                None,
                true,
                json!([{"name": "w", "offset_bits": 0, "bit_width": null,
                        "type": {"kind": "record", "tag": "anon_4", "size": 4}}]),
            ),
            rec("anon_3", None, true, json!([])),
            rec("anon_4", None, true, json!([])),
        ];
        let p = anon_paths(&types);
        let at = |prefix: &str, base_bits, member: Option<&str>| Path {
            root: "struct s".into(),
            prefix: prefix.into(),
            base_bits,
            member: member.map(str::to_string),
        };
        assert_eq!(p["anon_1"], at("u.", 32, Some("u")));
        assert_eq!(
            p["anon_2"],
            at("", 64, None),
            "un miembro sin nombre: sus campos se ven en el padre"
        );
        assert_eq!(p["anon_3"], at("v[0].", 96, Some("v[0]")), "el elemento de un arreglo");
        assert_eq!(
            p["anon_4"],
            at("w.", 64, Some("w")),
            "un anónimo dentro de otro, sumando los offsets"
        );
    }

    #[test]
    fn genera_las_aserciones() {
        let ir = json!({
            "constants": [
                {"name": "A", "c": "( 1 << 2 )", "value": 4, "unsigned": false, "size": 4,
                 "header": "include/uapi/linux/a.h"},
                {"name": "E1", "c": "E1", "value": 1, "unsigned": true, "size": 4,
                 "header": "include/uapi/linux/a.h"}
            ],
            "ioctls": [
                {"name": "IO", "dir": {"int": 0}, "type": {"int": 1}, "nr": {"int": 2}, "size": {"int": 0},
                 "params": [], "header": "arch/x86/include/uapi/asm/b.h"}
            ],
            "types": [
                rec("s", Some("struct s"), false,
                    json!([{"name": "a", "offset_bits": 0, "bit_width": null, "type": {"kind": "int", "size": 4}},
                           {"name": "b", "offset_bits": 32, "bit_width": 3, "type": {"kind": "int", "size": 4}}])),
                {"tag": "sigset_t", "c": "sigset_t", "uapi": false, "header": "arch/x86/include/asm/signal.h"}
            ]
        });
        let g = generate(&ir).unwrap();
        assert!(
            g.c.contains("#include <linux/a.h>\n#include <asm/b.h>\n#include <linux/x.h>\n"),
            "{}",
            g.c
        );
        assert!(
            g.c.contains("#ifdef A\n_Static_assert((long long)(A) == 4LL, \"A == 4\");"),
            "{}",
            g.c
        );
        assert!(g.c.contains("#else\n#pragma message(\"AUSENTE A\")\n#endif"), "{}", g.c);
        assert!(!g.c.contains("#ifdef E1"), "un enumerador va directo: {}", g.c);
        assert!(
            g.c.contains("_Static_assert((unsigned)(IO) == 258U, \"IO == 258\");"),
            "{}",
            g.c
        );
        assert!(g.c.contains("_Static_assert(sizeof(struct s) == 8,"), "{}", g.c);
        assert!(g.c.contains("_Static_assert(_Alignof(struct s) == 4,"), "{}", g.c);
        assert!(
            g.c.contains("_Static_assert(__builtin_offsetof(struct s, a) * 8 == 0,"),
            "{}",
            g.c
        );
        assert!(
            !g.c.contains("struct s, b)"),
            "un campo de bits no va a offsetof: {}",
            g.c
        );
        assert_eq!(g.not_uapi, vec!["sigset_t (arch/x86/include/asm/signal.h)"]);
        // 2 por constante, 1 por ioctl, 2 del tipo y 2 del campo a.
        assert_eq!(g.checks, 2 * 2 + 1 + 2 + 2);
    }

    #[test]
    fn un_anonimo_inalcanzable_falla() {
        let ir = json!({"types": [rec("anon_9", None, true, json!([]))]});
        assert!(generate(&ir).unwrap_err().contains("anon_9"));
    }
}
