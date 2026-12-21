//! Del IR a las aserciones: qué se compara con los headers de la UAPI en C y cómo se escribe.
//!
//! Cada ítem del IR (constante, ioctl, syscall, tipo y cada campo) da una o más aserciones `static_assert`, una por
//! línea del TU, todas con el `id` del ítem (`const NOMBRE`, `ioctl NOMBRE`, `syscall NOMBRE`, `type TAG`,
//! `field TAG.CAMPO`). Así clang dice en qué línea falló algo y la línea dice de qué ítem es: las excepciones (una
//! por ítem) se aplican sobre ese id.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// El valor que se le da a cada parámetro de un ioctl con parámetros (`EVIOCGNAME(len)`, `EVIOCGBIT(ev, len)`).
const PARAM: i128 = 16;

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
    /// Lo que no se compara, por motivo, con cuántos ítems.
    pub skipped: BTreeMap<&'static str, usize>,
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
fn eval(e: &Value, what: &str) -> Result<i128, String> {
    if e.get("int").is_some() {
        return int(e, "int", what);
    }
    if e.get("param").is_some() {
        return Ok(PARAM);
    }
    let (Some(l), Some(r), Some(op)) = (e.get("l"), e.get("r"), e["op"].as_str()) else {
        return Err(format!("IR inválido: {what}: expresión desconocida {e}"));
    };
    let (l, r) = (eval(l, what)?, eval(r, what)?);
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
        let (dir, size, ty, nr) = (
            eval(&i["dir"], &what)?,
            eval(&i["size"], &what)?,
            eval(&i["type"], &what)?,
            eval(&i["nr"], &what)?,
        );
        let v = ((dir << 30) | (size << 16) | (ty << 8) | nr) & 0xffff_ffff;
        let params = i["params"].as_array().map_or(0, Vec::len);
        let call = if params == 0 {
            name.to_string()
        } else {
            format!("{name}({})", vec![PARAM.to_string(); params].join(","))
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

    for t in list(ir, "types")? {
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
            skip(&mut p, "tipos anónimos (no tienen nombre en C)");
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
        for f in t["fields"]
            .as_array()
            .ok_or_else(|| format!("IR inválido: {what} sin 'fields'"))?
        {
            let name = f["name"].as_str().unwrap_or("");
            if name.is_empty() {
                skip(&mut p, "campos sin nombre");
                continue;
            }
            if !f["bit_width"].is_null() {
                skip(&mut p, "campos bitfield");
                continue;
            }
            let bits = int(f, "offset_bits", &format!("{what}.{name}"))?;
            if bits % 8 != 0 {
                return Err(format!(
                    "IR inválido: {what}.{name} no es bitfield y su offset_bits {bits} no es múltiplo de 8"
                ));
            }
            p.asserts.push(assert_line(
                &format!("field {tag}.{name}"),
                &format!("__builtin_offsetof({c}, {name}) == {}", bits / 8),
                "offsetof",
            ));
            p.fields += 1;
        }
        p.types += 1;
    }
    p.includes = includes.into_iter().collect();
    Ok(p)
}

/// El TU: los includes y una aserción por línea. Devuelve el texto y, por número de línea (desde 1), el id.
pub fn render(p: &Plan) -> (String, BTreeMap<usize, String>) {
    let mut tu = String::from(
        "// GENERADO por midland-ir-oracle. No editar: compara el IR con los headers de la UAPI.\n\
         // Una aserción por línea; el mensaje de cada una dice de qué ítem es.\n",
    );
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
        json!({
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
                    {"name": "wd", "offset_bits": 0, "bit_width": null},
                    {"name": "len", "offset_bits": 96, "bit_width": null},
                    {"name": "", "offset_bits": 32, "bit_width": null},
                    {"name": "flags", "offset_bits": 40, "bit_width": 3}]},
                {"tag": "epoll_event", "c": "struct epoll_event", "header": "include/uapi/linux/eventpoll.h", "uapi": true,
                 "anonymous": false, "incomplete": false, "size": 12, "align": 1,
                 "fields": [{"name": "events", "offset_bits": 0, "bit_width": null}, {"name": "data", "offset_bits": 32, "bit_width": null}]},
                {"tag": "Elf32_Dyn", "c": "Elf32_Dyn", "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": false, "incomplete": false, "size": 8, "align": 4, "fields": []},
                {"tag": "sigset_t", "c": "sigset_t", "header": "arch/x86/include/asm/signal.h", "uapi": false,
                 "anonymous": false, "incomplete": false, "size": 8, "align": 8, "fields": []},
                {"tag": "anon_3", "c": null, "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": true, "incomplete": false, "size": 8, "align": 8, "fields": []},
                {"tag": "opaco", "c": "struct opaco", "header": "include/uapi/linux/elf.h", "uapi": true,
                 "anonymous": false, "incomplete": true, "size": 0, "align": 1, "fields": []}
            ]
        })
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
        // EVIOCGBIT(16, 16): el tamaño y el nr valen 16 y 0x20 + 16
        let t = texts(&p, "ioctl EVIOCGBIT")[0];
        let v = (2u64 << 30) | (16 << 16) | (69 << 8) | 48;
        assert!(t.contains("(EVIOCGBIT(16,16))"), "{t}");
        assert!(t.contains(&format!("== {v}ULL")), "{t}");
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
        assert_eq!(p.fields, 4);
        let t = texts(&p, "type inotify_event");
        assert!(t[0].contains("sizeof(struct inotify_event) == 16"));
        assert!(t[1].contains("__alignof__(struct inotify_event) == 4"));
        assert!(
            texts(&p, "field inotify_event.len")[0].contains("__builtin_offsetof(struct inotify_event, len) == 12")
        );
        assert!(texts(&p, "type Elf32_Dyn")[0].contains("sizeof(Elf32_Dyn) == 8"));
        assert_eq!(p.skipped["campos bitfield"], 1);
        assert_eq!(p.skipped["campos sin nombre"], 1);
        assert_eq!(p.skipped["tipos anónimos (no tienen nombre en C)"], 1);
        assert_eq!(p.skipped["tipos incompletos"], 1);
        assert_eq!(p.skipped["tipos que no son UAPI (uapi:false o header interno)"], 1);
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
