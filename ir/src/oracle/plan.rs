//! Del IR a las aserciones: qué se compara con los headers de la UAPI en C y cómo se escribe.
//!
//! Cada ítem del IR (constante, ioctl, syscall, tipo y cada campo) da una o más aserciones `static_assert`, una por
//! línea del TU, todas con el `id` del ítem (`const NOMBRE`, `ioctl NOMBRE`, `syscall NOMBRE`, `type TAG`,
//! `field TAG.CAMPO`). Así clang dice en qué línea falló algo y la línea dice de qué ítem es: las excepciones (una
//! por ítem) se aplican sobre ese id.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// El valor del parámetro número `k` (desde 0) de un ioctl con parámetros (`EVIOCGNAME(len)`, `EVIOCGBIT(ev, len)`):
/// impar y distinto de los demás del mismo ioctl (5, 7, 9...), para que una expresión del IR que confunda un parámetro
/// con otro (`len` por `ev`) o los use de más no dé el mismo número por casualidad. Chico: `ev` suma al `nr` (8 bits).
fn param_value(k: usize) -> i128 {
    5 + 2 * k as i128
}

#[derive(Debug, PartialEq, Eq)]
pub struct Assertion {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Los headers de origen de los ítems, como los incluye C (`linux/futex.h`, `asm/signal.h`), sin repetir.
    pub includes: Vec<String>,
    pub asserts: Vec<Assertion>,
    pub constants: usize,
    /// De las constantes, las que son enumeradores (sólo se compara su valor).
    pub enumerators: usize,
    pub ioctls: usize,
    pub syscalls: usize,
    pub types: usize,
    pub fields: usize,
    /// De los tipos, los anónimos (sin nombre en C) comprobados a través de su padre.
    pub anonymous: usize,
    /// Los campos bitfield, cada uno con su id (`TAG.camino.campo`) y su porqué: clang no admite `__builtin_offsetof`
    /// de un bitfield ni `sizeof`, así que no se pueden comprobar en tiempo de compilación.
    pub bitfields: Vec<Skipped>,
    /// Lo que no se compara, por motivo, con cuántos ítems.
    pub skipped: BTreeMap<&'static str, usize>,
}

/// Un ítem que no se comprueba, con su porqué (el oráculo lo imprime uno por uno).
#[derive(Debug, PartialEq, Eq)]
pub struct Skipped {
    pub id: String,
    pub why: String,
}

impl Plan {
    /// Cada id distinto del plan (los ítems comparados).
    pub fn ids(&self) -> std::collections::BTreeSet<&str> {
        self.asserts.iter().map(|a| a.id.as_str()).collect()
    }
}

/// `include/uapi/linux/futex.h` → `linux/futex.h`; `arch/x86/include/uapi/asm/signal.h` → `asm/signal.h`. Un header
/// que no es de la UAPI (`include/linux/socket.h`, `arch/x86/include/asm/signal.h`) no tiene include en C: `None`.
pub fn include_of(header: &str) -> Option<&str> {
    header
        .strip_prefix("include/uapi/")
        .or_else(|| header.strip_prefix("arch/x86/include/uapi/"))
}

fn text<'a>(v: &'a Value, k: &str, what: &str) -> Result<&'a str, String> {
    v[k].as_str()
        .ok_or_else(|| format!("IR inválido: {what} sin '{k}' (texto)"))
}

fn int(v: &Value, k: &str, what: &str) -> Result<i128, String> {
    let n = &v[k];
    n.as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from))
        .ok_or_else(|| format!("IR inválido: {what} sin '{k}' (entero)"))
}

fn list<'a>(ir: &'a Value, k: &str) -> Result<&'a Vec<Value>, String> {
    ir[k].as_array().ok_or_else(|| format!("IR inválido: falta '{k}'"))
}

/// Un literal de C de `long long` o `unsigned long long` con ese valor.
fn lit(v: i128, unsigned: bool) -> String {
    if unsigned {
        format!("{v}ULL")
    } else if v == i128::from(i64::MIN) {
        "(-9223372036854775807LL-1)".to_string()
    } else if v < 0 {
        format!("(-{}LL)", -v)
    } else {
        format!("{v}LL")
    }
}

fn assert_line(id: &str, cond: &str, what: &str) -> Assertion {
    Assertion {
        id: id.to_string(),
        text: format!("static_assert({cond}, \"{id}: {what}\");"),
    }
}

/// El valor de una expresión de ioctl (`{"int": 5}`, `{"param": "len"}`, `{"l":…, "op": "+", "r":…}`).
fn eval(e: &Value, what: &str, params: &[&str]) -> Result<i128, String> {
    if e.get("int").is_some() {
        return int(e, "int", what);
    }
    if e.get("param").is_some() {
        let name = text(e, "param", what)?;
        let k = params
            .iter()
            .position(|p| *p == name)
            .ok_or_else(|| format!("IR inválido: {what}: el parámetro '{name}' no está en params {params:?}"))?;
        return Ok(param_value(k));
    }
    let (Some(l), Some(r), Some(op)) = (e.get("l"), e.get("r"), e["op"].as_str()) else {
        return Err(format!("IR inválido: {what}: expresión desconocida {e}"));
    };
    let (l, r) = (eval(l, what, params)?, eval(r, what, params)?);
    match op {
        "+" => Ok(l + r),
        "-" => Ok(l - r),
        "*" => Ok(l * r),
        "|" => Ok(l | r),
        "<<" => Ok(l << r),
        _ => Err(format!("IR inválido: {what}: operador {op} desconocido")),
    }
}

/// `const_types`: comparar también el tamaño y el signo de cada constante `#define`. El IR describe los tipos de C: en
/// C++ una constante de carácter (`'b'`, `ELFMAG1`, `DRM_IOCTL_BASE`) es `char` y no `int`, y no es una diferencia del
/// IR sino del lenguaje; en C++ sólo se compara el valor.
pub fn plan(ir: &Value, const_types: bool) -> Result<Plan, String> {
    let mut p = Plan::default();
    let mut includes = std::collections::BTreeSet::new();
    let skip = |p: &mut Plan, why: &'static str| *p.skipped.entry(why).or_default() += 1;

    for c in list(ir, "constants")? {
        let name = text(c, "name", "constante")?;
        let what = format!("constante {name}");
        let Some(inc) = include_of(text(c, "header", &what)?) else {
            skip(&mut p, "constantes de headers que no son UAPI");
            continue;
        };
        includes.insert(inc.to_string());
        let (v, unsigned, size) = (int(c, "value", &what)?, c["unsigned"].as_bool(), int(c, "size", &what)?);
        let unsigned = unsigned.ok_or_else(|| format!("IR inválido: {what} sin 'unsigned'"))?;
        let id = format!("const {name}");
        let cast = if unsigned { "unsigned long long" } else { "long long" };
        p.asserts.push(assert_line(
            &id,
            &format!("({cast})({name}) == {}", lit(v, unsigned)),
            "valor",
        ));
        // Un enumerador (el IR lo escribe con su propio nombre en `c`) tiene el tipo del enum en el IR, y en los
        // headers el de cada lenguaje (int en C23, el enum en C++): sólo se compara su valor. Una macro (`#define`)
        // tiene un tipo propio, y ése sí tiene que ser el mismo.
        let is_enum = text(c, "c", &what)? == name;
        if is_enum {
            p.enumerators += 1;
        } else if const_types {
            p.asserts
                .push(assert_line(&id, &format!("sizeof({name}) == {size}"), "tamaño"));
            let sign = if unsigned { ">" } else { "<" };
            p.asserts
                .push(assert_line(&id, &format!("(__typeof__({name}))-1 {sign} 0"), "signo"));
        }
        p.constants += 1;
    }

    for i in list(ir, "ioctls")? {
        let name = text(i, "name", "ioctl")?;
        let what = format!("ioctl {name}");
        let Some(inc) = include_of(text(i, "header", &what)?) else {
            skip(&mut p, "ioctls de headers que no son UAPI");
            continue;
        };
        includes.insert(inc.to_string());
        // x86_64: _IOC_NRSHIFT 0, _IOC_TYPESHIFT 8, _IOC_SIZESHIFT 16, _IOC_DIRSHIFT 30 (asm-generic/ioctl.h).
        let params: Vec<&str> = i["params"]
            .as_array()
            .ok_or_else(|| format!("IR inválido: {what} sin 'params'"))?
            .iter()
            .map(|p| {
                p.as_str()
                    .ok_or_else(|| format!("IR inválido: {what}: param que no es texto"))
            })
            .collect::<Result<_, _>>()?;
        let (dir, size, ty, nr) = (
            eval(&i["dir"], &what, &params)?,
            eval(&i["size"], &what, &params)?,
            eval(&i["type"], &what, &params)?,
            eval(&i["nr"], &what, &params)?,
        );
        let v = ((dir << 30) | (size << 16) | (ty << 8) | nr) & 0xffff_ffff;
        let call = if params.is_empty() {
            name.to_string()
        } else {
            let args: Vec<String> = (0..params.len()).map(|k| param_value(k).to_string()).collect();
            format!("{name}({})", args.join(","))
        };
        let id = format!("ioctl {name}");
        p.asserts.push(assert_line(
            &id,
            &format!("(unsigned long long)(unsigned int)({call}) == {}", lit(v, true)),
            "valor",
        ));
        p.ioctls += 1;
    }

    for s in list(ir, "syscalls")? {
        let name = text(s, "name", "syscall")?;
        let nr = int(s, "nr", &format!("syscall {name}"))?;
        includes.insert("asm/unistd.h".to_string());
        let id = format!("syscall {name}");
        p.asserts.push(assert_line(
            &id,
            &format!("(long long)(__NR_{name}) == {}", lit(nr, false)),
            "número",
        ));
        p.syscalls += 1;
    }

    let types = list(ir, "types")?;
    let by_tag: BTreeMap<&str, &Value> = types.iter().filter_map(|t| Some((t["tag"].as_str()?, t))).collect();
    let mut seen_anon = std::collections::BTreeSet::new();
    let mut anon_uapi = Vec::new();
    for t in types {
        let tag = text(t, "tag", "tipo")?;
        let what = format!("tipo {tag}");
        let uapi = t["uapi"]
            .as_bool()
            .ok_or_else(|| format!("IR inválido: {what} sin 'uapi'"))?;
        let inc = include_of(text(t, "header", &what)?);
        if !uapi || inc.is_none() {
            skip(&mut p, "tipos que no son UAPI (uapi:false o header interno)");
            continue;
        }
        if t["anonymous"].as_bool() == Some(true) {
            // Sin nombre en C: se comprueba a través de su padre, desde el tipo con nombre que lo contiene.
            anon_uapi.push(tag);
            continue;
        }
        if t["incomplete"].as_bool() == Some(true) {
            skip(&mut p, "tipos incompletos");
            continue;
        }
        includes.insert(inc.unwrap_or_default().to_string());
        let c = text(t, "c", &what)?;
        let id = format!("type {tag}");
        p.asserts.push(assert_line(
            &id,
            &format!("sizeof({c}) == {}", int(t, "size", &what)?),
            "sizeof",
        ));
        p.asserts.push(assert_line(
            &id,
            &format!("__alignof__({c}) == {}", int(t, "align", &what)?),
            "alignof",
        ));
        let cx = Root {
            c,
            tag,
            by_tag: &by_tag,
        };
        walk_fields(&mut p, &cx, &mut seen_anon, t, 0, "")?;
        p.types += 1;
    }
    if let Some(tag) = anon_uapi.iter().find(|t| !seen_anon.contains(**t)) {
        return Err(format!(
            "IR inválido: el tipo anónimo {tag} no es campo de ningún tipo UAPI con nombre: no hay cómo comprobarlo"
        ));
    }
    p.includes = includes.into_iter().collect();
    Ok(p)
}

/// El tipo con nombre desde el que se comprueba un campo, y todos los tipos del IR por su `tag`.
struct Root<'a> {
    /// Cómo se escribe en C (`struct epoll_event`, `Elf32_Dyn`).
    c: &'a str,
    tag: &'a str,
    by_tag: &'a BTreeMap<&'a str, &'a Value>,
}

/// El tipo anónimo (un `record` con `anonymous`) que es el tipo de un campo o el elemento de su arreglo: su `tag`.
fn anon_record<'a>(cx: &Root, ty: &'a Value) -> Option<&'a str> {
    let ty = if ty["kind"] == "array" { &ty["elem"] } else { ty };
    let tag = ty["tag"].as_str().filter(|_| ty["kind"] == "record")?;
    cx.by_tag
        .get(tag)
        .is_some_and(|t| t["anonymous"] == true)
        .then_some(tag)
}

/// Comprueba cada campo de `t` (un tipo con nombre, o uno anónimo alcanzado a través de su padre) con expresiones sobre
/// el tipo con nombre `cx`: `__builtin_offsetof(C, camino.campo)` (el offset desde el comienzo de `C`, que es `base` más
/// el del campo), `sizeof(((C*)0)->camino.campo)` y, en un entero, el signo. Un miembro anónimo de C11 (sin nombre, su
/// tipo es un struct o union anónimo) no agrega nada al camino: sus campos son campos de su padre. Un campo con nombre
/// de tipo anónimo suma su nombre al camino (`d_un.d_val`, `data[0].x` si es un arreglo), y de él también se comprueban
/// el tamaño y la alineación. Un bitfield no se comprueba (clang no admite offsetof ni sizeof de uno): queda en
/// `p.bitfields`, con su porqué.
fn walk_fields(
    p: &mut Plan,
    cx: &Root,
    seen: &mut std::collections::BTreeSet<String>,
    t: &Value,
    base: i128,
    path: &str,
) -> Result<(), String> {
    let what = format!("tipo {}", t["tag"].as_str().unwrap_or("?"));
    let join = |name: &str| {
        if path.is_empty() {
            name.to_string()
        } else {
            format!("{path}.{name}")
        }
    };
    for f in t["fields"]
        .as_array()
        .ok_or_else(|| format!("IR inválido: {what} sin 'fields'"))?
    {
        let name = f["name"].as_str().unwrap_or("");
        let shown = if name.is_empty() { "<sin nombre>" } else { name };
        let label = format!("{}.{}", cx.tag, join(shown));
        let bits = int(f, "offset_bits", &format!("{what}.{shown}"))?;
        if !f["bit_width"].is_null() {
            let w = int(f, "bit_width", &label)?;
            p.bitfields.push(Skipped {
                id: format!("field {label}"),
                why: format!(
                    "bitfield de {w} bits en el bit {} de {}: clang no admite offsetof ni sizeof de un bitfield",
                    base * 8 + bits,
                    cx.tag
                ),
            });
            continue;
        }
        if bits % 8 != 0 {
            return Err(format!(
                "IR inválido: {what}.{shown} no es bitfield y su offset_bits {bits} no es múltiplo de 8"
            ));
        }
        let at = base + bits / 8;
        let ty = &f["type"];
        let anon = anon_record(cx, ty);
        if name.is_empty() {
            let Some(a) = anon.filter(|_| ty["kind"] == "record") else {
                return Err(format!(
                    "IR inválido: {what}: campo sin nombre que no es un struct o union anónimo"
                ));
            };
            *p.skipped
                .entry("miembros anónimos sin nombre (sólo se comprueban sus campos: no hay expresión para ellos)")
                .or_default() += 1;
            p.anonymous += 1;
            seen.insert(a.to_string());
            walk_fields(p, cx, seen, cx.by_tag[a], at, path)?;
            continue;
        }
        let expr = join(name);
        let id = format!("field {label}");
        let member = format!("((({}*)0)->{expr})", cx.c);
        p.asserts.push(assert_line(
            &id,
            &format!("__builtin_offsetof({}, {expr}) == {at}", cx.c),
            "offsetof",
        ));
        let size = match ty["size"].as_i64() {
            Some(n) => format!("sizeof({member}) == {n}"),
            None if ty["kind"] == "array" && ty["count"] == -1 => format!(
                "sizeof({member}[0]) == {}",
                int(&ty["elem"], "size", &format!("{what}.{name}"))?
            ),
            None => return Err(format!("IR inválido: {what}.{name} sin 'size'")),
        };
        p.asserts.push(assert_line(&id, &size, "sizeof del campo"));
        if ty["kind"] == "int" {
            if ty["c"].as_str().is_some_and(|c| c.starts_with("enum ")) {
                *p.skipped
                    .entry("signo de campos enum (en C++ el cast de -1 a un enum no es constante)")
                    .or_default() += 1;
            } else {
                let signed = ty["signed"]
                    .as_bool()
                    .ok_or_else(|| format!("IR inválido: {what}.{name} sin 'signed'"))?;
                let sign = if signed { "<" } else { ">" };
                p.asserts.push(assert_line(
                    &id,
                    &format!("(__typeof__({member}))-1 {sign} 0"),
                    "signo del campo",
                ));
            }
        }
        if let Some(a) = anon {
            let inner = if ty["kind"] == "array" {
                format!("{expr}[0]")
            } else {
                expr
            };
            if ty["kind"] == "record" {
                p.asserts.push(assert_line(
                    &id,
                    &format!("__alignof__({member}) == {}", int(cx.by_tag[a], "align", a)?),
                    "alignof del campo",
                ));
            }
            p.anonymous += 1;
            seen.insert(a.to_string());
            walk_fields(p, cx, seen, cx.by_tag[a], at, &inner)?;
        }
        p.fields += 1;
    }
    Ok(())
}

/// El TU: los includes y una aserción por línea. Devuelve el texto y, por número de línea (desde 1), el id.
pub fn render(p: &Plan) -> (String, BTreeMap<usize, String>) {
    let mut tu = String::from(
        "// GENERADO por midland-ir-oracle. No editar: compara el IR con los headers de la UAPI.\n\
         // Una aserción por línea; el mensaje de cada una dice de qué ítem es.\n",
    );
    // sound/asound.h define SNDRV_PCM_FORMAT_S16 y las demás de su familia sólo bajo `#ifdef SNDRV_LITTLE_ENDIAN` (es
    // `_LE` o `_BE` según el endianness): el header de userspace espera que lo defina quien lo incluye, como alsa-lib,
    // y el IR (kernel de x86_64) las resolvió a la variante little endian, que es la de esta arquitectura.
    tu.push_str("#define SNDRV_LITTLE_ENDIAN 1\n");
    for i in &p.includes {
        let _ = writeln!(tu, "#include <{i}>");
    }
    let mut lines = BTreeMap::new();
    let mut n = tu.lines().count();
    for a in &p.asserts {
        n += 1;
        tu.push_str(&a.text);
        tu.push('\n');
        lines.insert(n, a.id.clone());
    }
    (tu, lines)
}

/// Lo que el sabotaje de las pruebas altera en el IR: una constante, un tamaño y un offset. Devuelve los ids que el
/// oráculo tiene que ver fallar, o error si el IR no tiene el ítem (así un IR sin ellos no pasa por bueno).
pub fn sabotage(ir: &mut Value) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    let c = ir["constants"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|c| c["name"] == "FUTEX_WAKE"))
        .ok_or("sabotaje: el IR no tiene FUTEX_WAKE")?;
    c["value"] = Value::from(c["value"].as_i64().unwrap_or(0) + 1);
    ids.push("const FUTEX_WAKE".to_string());
    let types = ir["types"].as_array_mut().ok_or("sabotaje: el IR no tiene 'types'")?;
    let t = types
        .iter_mut()
        .find(|t| t["tag"] == "inotify_event")
        .ok_or("sabotaje: el IR no tiene inotify_event")?;
    t["size"] = Value::from(t["size"].as_i64().unwrap_or(0) + 1);
    ids.push("type inotify_event".to_string());
    let t = types
        .iter_mut()
        .find(|t| t["tag"] == "epoll_event")
        .ok_or("sabotaje: el IR no tiene epoll_event")?;
    let f = t["fields"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|f| f["name"] == "data"))
        .ok_or("sabotaje: epoll_event no tiene el campo data")?;
    f["offset_bits"] = Value::from(f["offset_bits"].as_i64().unwrap_or(0) + 64);
    ids.push("field epoll_event.data".to_string());
    Ok(ids)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// Un IR chico con un ítem de cada clase, y los casos que cambian lo que se escribe.
    pub fn ir_chico() -> Value {
        let (ent_s4, ent_u4, ent_u8, ent_u2) = (
            json!({"kind": "int", "c": "int", "signed": true, "size": 4}),
            json!({"kind": "int", "c": "unsigned int", "signed": false, "size": 4}),
            json!({"kind": "int", "c": "unsigned long long", "signed": false, "size": 8}),
            json!({"kind": "int", "c": "unsigned short", "signed": false, "size": 2}),
        );
        let ir = json!({
            "constants": [
                {"name": "FUTEX_WAKE", "c": "1", "header": "include/uapi/linux/futex.h", "value": 1, "unsigned": false, "size": 4},
                {"name": "RUSAGE_BOTH", "c": "( - 2 )", "header": "include/uapi/linux/resource.h", "value": -2, "unsigned": false, "size": 4},
                {"name": "PERF_CONTEXT_HV", "c": "( 0 - 32 )", "header": "include/uapi/linux/perf_event.h", "value": 18446744073709551584u64, "unsigned": true, "size": 8},
                {"name": "SIGKILL", "c": "9", "header": "arch/x86/include/uapi/asm/signal.h", "value": 9, "unsigned": false, "size": 4},
                {"name": "INTERNA", "c": "3", "header": "include/linux/sched.h", "value": 3, "unsigned": false, "size": 4},
                {"name": "MEMBARRIER_CMD_QUERY", "c": "MEMBARRIER_CMD_QUERY", "header": "include/uapi/linux/membarrier.h",
                 "value": 0, "unsigned": true, "size": 4}
            ],
            "ioctls": [
                {"name": "RNDGETENTCNT", "header": "include/uapi/linux/random.h", "dir": {"int": 2}, "size": {"int": 4},
                 "type": {"int": 82}, "nr": {"int": 0}, "params": []},
                {"name": "EVIOCGBIT", "header": "include/uapi/linux/input.h", "dir": {"int": 2}, "size": {"param": "len"},
                 "type": {"int": 69}, "nr": {"l": {"int": 32}, "op": "+", "r": {"param": "ev"}}, "params": ["ev", "len"]}
            ],
            "syscalls": [{"name": "read", "nr": 0}, {"name": "tgkill", "nr": 234}],
            "types": [
                {"tag": "inotify_event", "c": "struct inotify_event", "header": "include/uapi/linux/inotify.h", "uapi": true,
                 "anonymous": false, "incomplete": false, "size": 16, "align": 4, "fields": [
                    {"name": "wd", "offset_bits": 0, "bit_width": null, "type": ent_s4},
                    {"name": "len", "offset_bits": 96, "bit_width": null, "type": ent_u4},
                    {"name": "", "offset_bits": 32, "bit_width": null, "type": {"kind": "record", "tag": "anon_3", "size": 4, "union": false}},
                    {"name": "flags", "offset_bits": 40, "bit_width": 3, "type": ent_u4}]},
                {"tag": "epoll_event", "c": "struct epoll_event", "header": "include/uapi/linux/eventpoll.h", "uapi": true,
                 "anonymous": false, "incomplete": false, "size": 12, "align": 1,
                 "fields": [{"name": "events", "offset_bits": 0, "bit_width": null, "type": ent_u4},
                            {"name": "data", "offset_bits": 32, "bit_width": null, "type": ent_u8}]},
                {"tag": "Elf32_Dyn", "c": "Elf32_Dyn", "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": false, "incomplete": false, "size": 24, "align": 4, "fields": [
                    {"name": "d_un", "offset_bits": 0, "bit_width": null, "type": {"kind": "record", "tag": "anon_4", "size": 4, "union": true}},
                    {"name": "arr", "offset_bits": 32, "bit_width": null, "type": {"kind": "array", "c": "struct {...}[2]", "count": 2, "size": 16,
                        "elem": {"kind": "record", "tag": "anon_5", "size": 8, "union": false}}},
                    {"name": "flex", "offset_bits": 160, "bit_width": null, "type": {"kind": "array", "c": "int[]", "count": -1, "elem": ent_s4}},
                    {"name": "modo", "offset_bits": 160, "bit_width": null, "type": {"kind": "int", "c": "enum modo", "signed": false, "size": 4}}]},
                {"tag": "sigset_t", "c": "sigset_t", "header": "arch/x86/include/asm/signal.h", "uapi": false,
                 "anonymous": false, "incomplete": false, "size": 8, "align": 8, "fields": []},
                {"tag": "anon_3", "c": null, "header": "include/uapi/linux/inotify.h", "uapi": true,
                 "anonymous": true, "incomplete": false, "size": 4, "align": 2, "fields": [
                    {"name": "a", "offset_bits": 0, "bit_width": null, "type": ent_u2},
                    {"name": "b", "offset_bits": 16, "bit_width": null, "type": ent_u2}]},
                {"tag": "anon_4", "c": null, "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": true, "incomplete": false, "size": 4, "align": 4, "fields": [
                    {"name": "d_val", "offset_bits": 0, "bit_width": null, "type": ent_s4},
                    {"name": "d_ptr", "offset_bits": 0, "bit_width": null, "type": ent_u4}]},
                {"tag": "anon_5", "c": null, "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": true, "incomplete": false, "size": 8, "align": 4, "fields": [
                    {"name": "x", "offset_bits": 0, "bit_width": null, "type": ent_u4},
                    {"name": "y", "offset_bits": 32, "bit_width": null, "type": ent_u4}]},
                {"tag": "opaco", "c": "struct opaco", "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": false, "incomplete": true, "size": 0, "align": 1, "fields": []}
            ]
        });
        ir
    }

    fn texts<'a>(p: &'a Plan, id: &str) -> Vec<&'a str> {
        p.asserts
            .iter()
            .filter(|a| a.id == id)
            .map(|a| a.text.as_str())
            .collect()
    }

    #[test]
    fn includes_de_los_headers_uapi() {
        assert_eq!(include_of("include/uapi/linux/futex.h"), Some("linux/futex.h"));
        assert_eq!(
            include_of("include/uapi/asm-generic/ioctl.h"),
            Some("asm-generic/ioctl.h")
        );
        assert_eq!(include_of("arch/x86/include/uapi/asm/signal.h"), Some("asm/signal.h"));
        assert_eq!(include_of("include/linux/socket.h"), None);
        assert_eq!(include_of("arch/x86/include/asm/signal.h"), None);
    }

    #[test]
    fn constantes_con_signo_y_tamano() {
        let p = plan(&ir_chico(), true).unwrap();
        assert_eq!(p.constants, 5);
        assert_eq!(p.enumerators, 1);
        let t = texts(&p, "const MEMBARRIER_CMD_QUERY");
        assert_eq!(t.len(), 1, "un enumerador sólo compara su valor: {t:?}");
        assert!(t[0].contains("(unsigned long long)(MEMBARRIER_CMD_QUERY) == 0ULL"));
        let t = texts(&p, "const RUSAGE_BOTH");
        assert!(t[0].contains("(long long)(RUSAGE_BOTH) == (-2LL)"), "{t:?}");
        assert!(t[1].contains("sizeof(RUSAGE_BOTH) == 4"));
        assert!(t[2].contains("(__typeof__(RUSAGE_BOTH))-1 < 0"));
        let t = texts(&p, "const PERF_CONTEXT_HV");
        assert!(t[0].contains("(unsigned long long)(PERF_CONTEXT_HV) == 18446744073709551584ULL"));
        assert!(t[1].contains("sizeof(PERF_CONTEXT_HV) == 8"));
        assert!(t[2].contains("-1 > 0"));
        assert_eq!(p.skipped["constantes de headers que no son UAPI"], 1);
        assert!(p.includes.contains(&"asm/signal.h".to_string()));
        assert!(!p.includes.iter().any(|i| i.contains("sched")));
    }

    #[test]
    fn sin_tipos_de_constantes_queda_el_valor() {
        let p = plan(&ir_chico(), false).unwrap();
        for id in ["const FUTEX_WAKE", "const RUSAGE_BOTH", "const MEMBARRIER_CMD_QUERY"] {
            assert_eq!(texts(&p, id).len(), 1, "{id}");
        }
        assert_eq!(p.constants, 5);
    }

    #[test]
    fn ioctls_con_la_codificacion_de_x86() {
        let p = plan(&ir_chico(), true).unwrap();
        // _IOR('R', 0, int): (2 << 30) | (4 << 16) | ('R' << 8) | 0
        assert!(texts(&p, "ioctl RNDGETENTCNT")[0].ends_with("== 2147766784ULL, \"ioctl RNDGETENTCNT: valor\");"));
        // EVIOCGBIT(ev, len) con ev = 5 y len = 7 (impares y distintos, por el orden de params): el tamaño vale 7 y
        // el nr 0x20 + 5. Con el mismo valor en los dos, confundir `ev` con `len` pasaría sin que se note.
        let t = texts(&p, "ioctl EVIOCGBIT")[0];
        let v = (2u64 << 30) | (7 << 16) | (69 << 8) | 37;
        assert!(t.contains("(EVIOCGBIT(5,7))"), "{t}");
        assert!(t.contains(&format!("== {v}ULL")), "{t}");
        let mut ir = ir_chico();
        ir["ioctls"][1]["size"] = json!({"param": "otro"});
        assert!(
            plan(&ir, true)
                .unwrap_err()
                .contains("el parámetro 'otro' no está en params")
        );
    }

    #[test]
    fn los_valores_de_los_parametros_son_impares_y_distintos() {
        let v: Vec<i128> = (0..8).map(param_value).collect();
        assert!(v.iter().all(|n| n % 2 == 1));
        assert_eq!(v.iter().collect::<std::collections::BTreeSet<_>>().len(), v.len());
    }

    #[test]
    fn syscalls_por_su_numero() {
        let p = plan(&ir_chico(), true).unwrap();
        assert!(texts(&p, "syscall tgkill")[0].contains("(long long)(__NR_tgkill) == 234LL"));
        assert!(p.includes.contains(&"asm/unistd.h".to_string()));
    }

    #[test]
    fn tipos_con_sus_campos_y_lo_que_se_salta() {
        let p = plan(&ir_chico(), true).unwrap();
        assert_eq!(p.types, 3);
        assert_eq!(p.anonymous, 3);
        assert_eq!(p.fields, 14);
        let t = texts(&p, "type inotify_event");
        assert!(t[0].contains("sizeof(struct inotify_event) == 16"));
        assert!(t[1].contains("__alignof__(struct inotify_event) == 4"));
        let t = texts(&p, "field inotify_event.len");
        assert!(t[0].contains("__builtin_offsetof(struct inotify_event, len) == 12"));
        assert!(t[1].contains("sizeof((((struct inotify_event*)0)->len)) == 4"), "{t:?}");
        assert!(
            t[2].contains("(__typeof__((((struct inotify_event*)0)->len)))-1 > 0"),
            "{t:?}"
        );
        assert!(texts(&p, "field inotify_event.wd")[2].contains("-1 < 0"));
        assert!(texts(&p, "type Elf32_Dyn")[0].contains("sizeof(Elf32_Dyn) == 24"));
        assert_eq!(p.skipped["tipos incompletos"], 1);
        assert_eq!(p.skipped["tipos que no son UAPI (uapi:false o header interno)"], 1);
    }

    #[test]
    fn los_tipos_anonimos_se_comprueban_por_su_padre() {
        let p = plan(&ir_chico(), true).unwrap();
        // Un miembro anónimo de C11 no suma al camino: sus campos son del padre, con el offset del miembro (bit 32 = 4).
        assert!(texts(&p, "field inotify_event.a")[0].contains("__builtin_offsetof(struct inotify_event, a) == 4"));
        assert!(texts(&p, "field inotify_event.b")[0].contains("__builtin_offsetof(struct inotify_event, b) == 6"));
        assert_eq!(
            p.skipped["miembros anónimos sin nombre (sólo se comprueban sus campos: no hay expresión para ellos)"],
            1
        );
        // Un campo con nombre de tipo anónimo: su tamaño y alineación, y sus campos con el camino por el nombre.
        let t = texts(&p, "field Elf32_Dyn.d_un");
        assert!(
            t.iter().any(|l| l.contains("sizeof((((Elf32_Dyn*)0)->d_un)) == 4")),
            "{t:?}"
        );
        assert!(
            t.iter()
                .any(|l| l.contains("__alignof__((((Elf32_Dyn*)0)->d_un)) == 4")),
            "{t:?}"
        );
        assert!(texts(&p, "field Elf32_Dyn.d_un.d_ptr")[0].contains("__builtin_offsetof(Elf32_Dyn, d_un.d_ptr) == 0"));
        // En un arreglo de anónimos, por el primer elemento y con el offset del arreglo (bit 32 = 4) sumado.
        assert!(texts(&p, "field Elf32_Dyn.arr[0].y")[0].contains("__builtin_offsetof(Elf32_Dyn, arr[0].y) == 8"));
        // Un arreglo sin tamaño (flexible): el tamaño de su elemento.
        assert!(texts(&p, "field Elf32_Dyn.flex")[1].contains("sizeof((((Elf32_Dyn*)0)->flex)[0]) == 4"));
        // El signo de un enum no se compara (en C++ el cast de -1 a un enum no es constante) y se cuenta.
        assert_eq!(texts(&p, "field Elf32_Dyn.modo").len(), 2);
        assert_eq!(
            p.skipped["signo de campos enum (en C++ el cast de -1 a un enum no es constante)"],
            1
        );
        // Un anónimo que ningún tipo con nombre contiene no se puede comprobar: error, no silencio.
        let mut ir = ir_chico();
        ir["types"][0]["fields"].as_array_mut().unwrap().remove(2);
        assert!(
            plan(&ir, true)
                .unwrap_err()
                .contains("anon_3 no es campo de ningún tipo")
        );
        // Un campo sin nombre que no es un anónimo tampoco.
        let mut ir = ir_chico();
        ir["types"][0]["fields"][0]["name"] = json!("");
        assert!(
            plan(&ir, true)
                .unwrap_err()
                .contains("campo sin nombre que no es un struct o union anónimo")
        );
    }

    #[test]
    fn los_bitfields_se_listan_uno_por_uno_con_su_porque() {
        let p = plan(&ir_chico(), true).unwrap();
        assert_eq!(p.bitfields.len(), 1);
        assert_eq!(p.bitfields[0].id, "field inotify_event.flags");
        assert!(
            p.bitfields[0].why.contains("3 bits en el bit 40"),
            "{:?}",
            p.bitfields[0]
        );
        assert!(p.bitfields[0].why.contains("clang no admite offsetof ni sizeof"));
        assert!(!p.asserts.iter().any(|a| a.id == "field inotify_event.flags"));
    }

    #[test]
    fn el_tu_define_el_endianness_de_asound_antes_de_incluir() {
        let (tu, _) = render(&plan(&ir_chico(), true).unwrap());
        let e = tu.find("#define SNDRV_LITTLE_ENDIAN 1\n").unwrap();
        assert!(e < tu.find("#include <").unwrap());
    }

    #[test]
    fn el_tu_tiene_una_asercion_por_linea_y_su_mapa() {
        let p = plan(&ir_chico(), true).unwrap();
        let (tu, lines) = render(&p);
        assert_eq!(lines.len(), p.asserts.len());
        let all: Vec<&str> = tu.lines().collect();
        for (n, id) in &lines {
            let l = all[n - 1];
            assert!(l.starts_with("static_assert("), "línea {n}: {l}");
            assert!(l.contains(&format!("\"{id}: ")), "línea {n}: {l}");
        }
        assert!(tu.contains("#include <linux/futex.h>\n"));
    }

    #[test]
    fn un_ir_invalido_falla_con_lo_que_falta() {
        let mut ir = ir_chico();
        ir["constants"][0].as_object_mut().unwrap().remove("value");
        assert!(plan(&ir, true).unwrap_err().contains("FUTEX_WAKE"));
        let mut ir = ir_chico();
        ir["types"][0]["fields"][0]["offset_bits"] = json!(3);
        assert!(plan(&ir, true).unwrap_err().contains("múltiplo de 8"));
        assert!(plan(&json!({}), true).unwrap_err().contains("falta 'constants'"));
    }

    #[test]
    fn el_sabotaje_altera_tres_items_y_dice_cuales() {
        let mut ir = ir_chico();
        let ids = sabotage(&mut ir).unwrap();
        assert_eq!(
            ids,
            ["const FUTEX_WAKE", "type inotify_event", "field epoll_event.data"]
        );
        let p = plan(&ir, true).unwrap();
        assert!(texts(&p, "const FUTEX_WAKE")[0].contains("== 2LL"));
        assert!(texts(&p, "type inotify_event")[0].contains("== 17"));
        assert!(texts(&p, "field epoll_event.data")[0].contains("== 12"));
        assert!(sabotage(&mut json!({"constants": [], "types": []})).is_err());
    }
}
