//! Desde qué versión del kernel existe cada ítem, sobre la historia ya leída (sin git ni red: eso es git.rs).
//!
//! La historia es una foto por release, del piso (v4.0) al kernel fijado. Un ítem existe en una foto si:
//! - syscall: está en la tabla de x86_64 (`syscall_64.tbl`);
//! - constante o ioctl: su header (el del IR) lo define, o lo define algún otro header de la UAPI de esa foto con el
//!   mismo cuerpo que en la foto siguiente (se movió de header: input-event-codes.h salió de input.h en v4.4).
//!
//! `desde` es la primera foto de la racha que termina en el kernel fijado: si un ítem se sacó y volvió, cuenta desde
//! que volvió. Si la racha llega al piso, no tiene `desde`: Midland soporta Linux desde el piso.
//!
//! La corrección del piso: si la racha corta después del piso, pero en el piso el ítem ya estaba definido con el mismo
//! cuerpo en cualquier header del árbol (include/ y arch/x86/include/, no sólo la UAPI), también existía en el piso:
//! sólo se movió a la UAPI (TFD_* de include/linux/timerfd.h, EFD_* de include/linux/eventfd.h). Fuera del piso no se
//! aceptan los headers internos: PKEY_DISABLE_ACCESS estuvo en include/linux/pkeys.h desde v4.6, pero userspace no
//! lo podía usar hasta las syscalls de v4.9, cuando pasó a la UAPI.

use crate::cdefs::Defs;
use crate::version::Version;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Una versión del kernel: sus headers de la UAPI (y los de los ítems) ya leídos, y su tabla de syscalls.
pub struct Snapshot {
    pub version: Version,
    headers: HashMap<String, Rc<Defs>>,
    all: Defs,
    syscalls: HashSet<String>,
}

impl Snapshot {
    pub fn new(version: Version, headers: HashMap<String, Rc<Defs>>, syscalls: HashSet<String>) -> Self {
        let mut all = Defs::new();
        for defs in headers.values() {
            merge(&mut all, defs);
        }
        Snapshot {
            version,
            headers,
            all,
            syscalls,
        }
    }
}

/// Junta las definiciones de `from` en `into`.
pub fn merge(into: &mut Defs, from: &Defs) {
    for (name, bodies) in from {
        let v = into.entry(name.clone()).or_default();
        for b in bodies {
            if !v.contains(b) {
                v.push(b.clone());
            }
        }
    }
}

fn shares(a: &[String], b: &[String]) -> bool {
    a.iter().any(|x| b.contains(x))
}

/// Las fotos, de la del piso a la del kernel fijado, y el árbol de headers entero del piso.
pub struct History {
    snapshots: Vec<Snapshot>,
    floor_tree: Defs,
}

impl History {
    pub fn new(mut snapshots: Vec<Snapshot>, floor_tree: Defs) -> Result<Self, String> {
        snapshots.sort_by_key(|s| s.version);
        if snapshots.windows(2).any(|w| w[0].version == w[1].version) {
            return Err("dos fotos de la misma versión del kernel".into());
        }
        if snapshots.is_empty() {
            return Err("la historia no tiene ninguna versión".into());
        }
        Ok(History { snapshots, floor_tree })
    }

    pub fn floor(&self) -> Version {
        self.snapshots[0].version
    }

    pub fn versions(&self) -> Vec<Version> {
        self.snapshots.iter().map(|s| s.version).collect()
    }

    fn pinned(&self) -> &Snapshot {
        self.snapshots.last().unwrap()
    }

    /// `Some(versión)` si entró después del piso, `None` si ya estaba en el piso.
    pub fn syscall(&self, name: &str) -> Result<Option<Version>, String> {
        if !self.pinned().syscalls.contains(name) {
            return Err(format!(
                "la syscall {name} no está en la tabla de x86_64 del kernel fijado ({})",
                self.pinned().version
            ));
        }
        let mut i = self.snapshots.len() - 1;
        while i > 0 && self.snapshots[i - 1].syscalls.contains(name) {
            i -= 1;
        }
        Ok((i > 0).then(|| self.snapshots[i].version))
    }

    /// Lo mismo para una constante o un ioctl que el IR saca de `header`.
    pub fn item(&self, name: &str, header: &str) -> Result<Option<Version>, String> {
        let pinned = self.pinned();
        let Some(mut bodies) = pinned.headers.get(header).and_then(|d| d.get(name)).cloned() else {
            return Err(format!(
                "{name} no está definido en {header} del kernel fijado ({}), y el IR lo saca de ahí",
                pinned.version
            ));
        };
        let mut i = self.snapshots.len() - 1;
        while i > 0 {
            let prev = &self.snapshots[i - 1];
            if let Some(b) = prev.headers.get(header).and_then(|d| d.get(name)) {
                bodies = b.clone();
            } else {
                match prev.all.get(name) {
                    Some(b) if shares(b, &bodies) => bodies.retain(|x| b.contains(x)),
                    _ => break,
                }
            }
            i -= 1;
        }
        if i == 0 {
            return Ok(None);
        }
        if self.floor_tree.get(name).is_some_and(|b| shares(b, &bodies)) {
            return Ok(None);
        }
        Ok(Some(self.snapshots[i].version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs(pairs: &[(&str, &str)]) -> Rc<Defs> {
        let mut d = Defs::new();
        for (n, b) in pairs {
            d.entry(n.to_string()).or_default().push(b.to_string());
        }
        Rc::new(d)
    }

    fn snap(major: u32, minor: u32, headers: &[(&str, Rc<Defs>)], syscalls: &[&str]) -> Snapshot {
        Snapshot::new(
            Version::new(major, minor),
            headers.iter().map(|(p, d)| (p.to_string(), d.clone())).collect(),
            syscalls.iter().map(|s| s.to_string()).collect(),
        )
    }

    const H: &str = "include/uapi/linux/x.h";
    const OTHER: &str = "include/uapi/linux/old.h";

    #[test]
    fn syscall_desde_la_primera_version_que_la_tiene() {
        let h = History::new(
            vec![
                snap(4, 0, &[], &["read"]),
                snap(4, 3, &[], &["read", "membarrier"]),
                snap(5, 1, &[], &["read", "membarrier", "io_uring_setup"]),
            ],
            Defs::new(),
        )
        .unwrap();
        assert_eq!(h.syscall("read"), Ok(None));
        assert_eq!(h.syscall("membarrier"), Ok(Some(Version::new(4, 3))));
        assert_eq!(h.syscall("io_uring_setup"), Ok(Some(Version::new(5, 1))));
        assert!(h.syscall("nueva").unwrap_err().contains("no está en la tabla"));
    }

    #[test]
    fn la_racha_que_termina_en_el_fijado() {
        // Estuvo en 4.0, se sacó en 4.1 y volvió en 4.2: cuenta desde 4.2.
        let h = History::new(
            vec![
                snap(4, 0, &[], &["s"]),
                snap(4, 1, &[], &[]),
                snap(4, 2, &[], &["s"]),
                snap(4, 3, &[], &["s"]),
            ],
            Defs::new(),
        )
        .unwrap();
        assert_eq!(h.syscall("s"), Ok(Some(Version::new(4, 2))));
    }

    #[test]
    fn item_en_su_header() {
        let h = History::new(
            vec![
                snap(4, 0, &[(H, defs(&[("A", "1")]))], &[]),
                snap(4, 5, &[(H, defs(&[("A", "1"), ("B", "2")]))], &[]),
                // El cuerpo puede cambiar dentro del mismo header: sigue siendo el mismo ítem.
                snap(6, 0, &[(H, defs(&[("A", "0x1"), ("B", "2")]))], &[]),
            ],
            Defs::new(),
        )
        .unwrap();
        assert_eq!(h.item("A", H), Ok(None));
        assert_eq!(h.item("B", H), Ok(Some(Version::new(4, 5))));
        assert!(h.item("C", H).unwrap_err().contains("no está definido"));
    }

    #[test]
    fn item_que_se_movio_de_header() {
        // En 4.0 y 4.3 estaba en otro header de la UAPI; en 4.4 pasó a H con el mismo cuerpo.
        let h = History::new(
            vec![
                snap(4, 0, &[(OTHER, defs(&[("K", "30")]))], &[]),
                snap(4, 3, &[(OTHER, defs(&[("K", "30"), ("N", "7")]))], &[]),
                snap(4, 4, &[(H, defs(&[("K", "30"), ("N", "7")]))], &[]),
            ],
            Defs::new(),
        )
        .unwrap();
        assert_eq!(h.item("K", H), Ok(None));
        assert_eq!(h.item("N", H), Ok(Some(Version::new(4, 3))));
    }

    #[test]
    fn otro_cuerpo_en_otro_header_no_es_el_mismo_item() {
        // SYNC_IOC_MERGE: antes de la UAPI había uno con otro número.
        let h = History::new(
            vec![
                snap(4, 0, &[(OTHER, defs(&[("M", "_IOWR(m,1,s)")]))], &[]),
                snap(4, 7, &[(H, defs(&[("M", "_IOWR(m,3,s)")]))], &[]),
            ],
            Defs::new(),
        )
        .unwrap();
        assert_eq!(h.item("M", H), Ok(Some(Version::new(4, 7))));
    }

    #[test]
    fn correccion_del_piso_con_los_headers_internos() {
        let floor_tree = (*defs(&[("TFD_CLOEXEC", "O_CLOEXEC"), ("PKEY", "0x2")])).clone();
        let h = History::new(
            vec![
                snap(4, 0, &[], &[]),
                snap(4, 9, &[(H, defs(&[("PKEY", "0x1")]))], &[]),
                snap(
                    4,
                    10,
                    &[(H, defs(&[("TFD_CLOEXEC", "O_CLOEXEC"), ("PKEY", "0x1")]))],
                    &[],
                ),
            ],
            floor_tree,
        )
        .unwrap();
        // En el piso estaba en un header interno con el mismo cuerpo: sólo se movió a la UAPI.
        assert_eq!(h.item("TFD_CLOEXEC", H), Ok(None));
        // Con otro cuerpo no cuenta.
        assert_eq!(h.item("PKEY", H), Ok(Some(Version::new(4, 9))));
    }

    #[test]
    fn versiones_ordenadas_y_sin_repetir() {
        let h = History::new(vec![snap(4, 10, &[], &[]), snap(4, 9, &[], &[])], Defs::new()).unwrap();
        assert_eq!(h.versions(), [Version::new(4, 9), Version::new(4, 10)]);
        assert_eq!(h.floor(), Version::new(4, 9));
        assert!(History::new(vec![snap(4, 9, &[], &[]), snap(4, 9, &[], &[])], Defs::new()).is_err());
        assert!(History::new(vec![], Defs::new()).is_err());
    }
}
