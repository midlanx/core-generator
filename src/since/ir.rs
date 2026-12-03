//! El IR: qué pide (los nombres y los headers de las constantes y los ioctls) y el `desde` de cada ítem.

use crate::since::History;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Las secciones del IR con `desde`, y si sus ítems salen de un header (constantes, ioctls) o de la tabla (syscalls).
/// Los tipos no lo llevan: un struct puede crecer entre versiones (clone_args, sched_attr) y su `desde` no dice qué
/// tamaño entiende cada kernel.
const SECTIONS: [(&str, bool); 3] = [("syscalls", false), ("constants", true), ("ioctls", true)];

/// Lo que se lee de cada versión del kernel: los nombres de las constantes y los ioctls, y sus headers.
pub fn requested(ir: &Value) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let mut names = BTreeSet::new();
    let mut headers = BTreeSet::new();
    for (sec, _) in SECTIONS.iter().filter(|(_, h)| *h) {
        for it in items(ir, sec)? {
            let (name, header) = (field(it, sec, "name")?, field(it, sec, "header")?);
            names.insert(name.to_string());
            headers.insert(header.to_string());
        }
    }
    Ok((names, headers))
}

fn items<'a>(ir: &'a Value, sec: &str) -> Result<&'a Vec<Value>, String> {
    ir[sec].as_array().ok_or_else(|| format!("el IR no tiene '{sec}'"))
}

fn field<'a>(it: &'a Value, sec: &str, key: &str) -> Result<&'a str, String> {
    it[key]
        .as_str()
        .ok_or_else(|| format!("un ítem de '{sec}' sin '{key}': {it}"))
}

/// Lo que dejó `annotate`: cuántos ítems llevan `desde` por sección, y las syscalls con `desde` sin `sondeo` (no se
/// pueden probar antes de llamarlas).
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub with_since: Vec<(&'static str, usize, usize)>,
    pub unprobed: Vec<String>,
}

/// Escribe `desde` ("MAYOR.MENOR") en cada syscall, constante e ioctl que entró después del piso, y en la raíz
/// `disponibilidad`: el piso y las versiones que se leyeron. Lo que ya estaba en el piso no lleva `desde`.
pub fn annotate(ir: &mut Value, h: &History) -> Result<Summary, String> {
    let mut summary = Summary::default();
    for (sec, from_header) in SECTIONS {
        let arr = ir[sec]
            .as_array_mut()
            .ok_or_else(|| format!("el IR no tiene '{sec}'"))?;
        let mut n = 0;
        for it in arr.iter_mut() {
            let name = field(it, sec, "name")?.to_string();
            let since = if from_header {
                h.item(&name, field(it, sec, "header")?)?
            } else {
                h.syscall(&name)?
            };
            let o = it.as_object_mut().ok_or_else(|| format!("ítem inválido en '{sec}'"))?;
            o.remove("desde");
            if let Some(v) = since {
                o.insert("desde".into(), Value::String(v.to_string()));
                n += 1;
                if !from_header && !o.contains_key("sondeo") {
                    summary.unprobed.push(name);
                }
            }
        }
        summary.with_since.push((sec, n, arr.len()));
    }
    let versions: Vec<String> = h.versions().iter().map(ToString::to_string).collect();
    ir.as_object_mut().ok_or("el IR no es un objeto")?.insert(
        "disponibilidad".into(),
        json!({"piso": h.floor().to_string(), "versiones": versions}),
    );
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdefs::Defs;
    use crate::since::Snapshot;
    use crate::version::Version;
    use std::rc::Rc;

    const H: &str = "include/uapi/linux/x.h";

    fn history() -> History {
        let d = |pairs: &[(&str, &str)]| {
            let mut d = Defs::new();
            for (n, b) in pairs {
                d.insert(n.to_string(), vec![b.to_string()]);
            }
            Rc::new(d)
        };
        let s = |maj, min, defs: Rc<Defs>, sys: &[&str]| {
            Snapshot::new(
                Version::new(maj, min),
                [(H.to_string(), defs)].into(),
                sys.iter().map(|s| s.to_string()).collect(),
            )
        };
        History::new(
            vec![
                s(4, 0, d(&[("OLD", "1")]), &["read"]),
                s(
                    4,
                    3,
                    d(&[("OLD", "1"), ("NEW", "2")]),
                    &["read", "membarrier", "mlock2"],
                ),
            ],
            Defs::new(),
        )
        .unwrap()
    }

    fn ir() -> Value {
        json!({
            "schema": "midland-uapi/1",
            "syscalls": [
                {"name": "read", "nr": 0},
                {"name": "membarrier", "nr": 324, "sondeo": [0, 0, 0]},
                {"name": "mlock2", "nr": 325, "desde": "9.9"},
            ],
            "constants": [
                {"name": "OLD", "header": H, "value": 1},
                {"name": "NEW", "header": H, "value": 2},
            ],
            "ioctls": [],
            "types": [{"tag": "s"}],
        })
    }

    #[test]
    fn lo_que_pide_el_ir() {
        let (names, headers) = requested(&ir()).unwrap();
        assert_eq!(names.into_iter().collect::<Vec<_>>(), ["NEW", "OLD"]);
        assert_eq!(headers.into_iter().collect::<Vec<_>>(), [H]);
    }

    #[test]
    fn desde_solo_en_lo_que_entro_despues_del_piso() {
        let mut ir = ir();
        let s = annotate(&mut ir, &history()).unwrap();
        assert_eq!(ir["syscalls"][0].get("desde"), None);
        assert_eq!(ir["syscalls"][1]["desde"], "4.3");
        // Un `desde` que ya traía el IR se reemplaza por el calculado.
        assert_eq!(ir["syscalls"][2]["desde"], "4.3");
        assert_eq!(ir["constants"][0].get("desde"), None);
        assert_eq!(ir["constants"][1]["desde"], "4.3");
        assert_eq!(ir["types"][0].get("desde"), None);
        assert_eq!(
            ir["disponibilidad"],
            json!({"piso": "4.0", "versiones": ["4.0", "4.3"]})
        );
        assert_eq!(
            s.with_since,
            [("syscalls", 2, 3), ("constants", 1, 2), ("ioctls", 0, 0)]
        );
        assert_eq!(s.unprobed, ["mlock2"]);
    }

    #[test]
    fn un_item_que_el_kernel_fijado_no_tiene_falla() {
        let mut ir = ir();
        ir["constants"][0]["header"] = json!("include/uapi/linux/otro.h");
        assert!(annotate(&mut ir, &history()).unwrap_err().contains("no está definido"));
    }
}
