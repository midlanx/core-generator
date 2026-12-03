//! Las versiones del kernel: `MAYOR.MENOR`, los tags de release (`vX.Y`) y la versión del kernel fijado (su Makefile).

use std::fmt;

/// Una versión del kernel, `MAYOR.MENOR`. Se ordena por número (4.9 < 4.10), no como texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32) -> Self {
        Version { major, minor }
    }

    /// `X.Y`, dos enteros decimales sin ceros a la izquierda.
    pub fn parse(s: &str) -> Option<Self> {
        let (a, b) = s.split_once('.')?;
        Some(Version::new(number(a)?, number(b)?))
    }

    /// El tag de un release: `vX.Y` y nada más (`v6.1-rc1`, `v2.6.39` o `v6.1^{}` no lo son).
    pub fn from_release_tag(tag: &str) -> Option<Self> {
        Version::parse(tag.strip_prefix('v')?)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

fn number(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse().ok()
}

/// La versión del Makefile de la raíz del kernel: `VERSION = 7` y `PATCHLEVEL = 2`. El kernel fijado puede ser un -rc
/// (`EXTRAVERSION = -rc4`): cuenta como la versión a la que va a llegar, 7.2.
pub fn from_makefile(text: &str) -> Option<Version> {
    let var = |name: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == name).then(|| number(v.trim())).flatten()
        })
    };
    Some(Version::new(var("VERSION")?, var("PATCHLEVEL")?))
}

/// Los releases desde `floor` (incluido) hasta `pinned` (excluido: el kernel fijado se lee por su commit, no por su
/// tag), ordenados, a partir de la salida de `git ls-remote --tags`.
pub fn release_tags(ls_remote: &str, floor: Version, pinned: Version) -> Vec<Version> {
    let mut v: Vec<Version> = ls_remote
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1)?.strip_prefix("refs/tags/"))
        .filter_map(Version::from_release_tag)
        .filter(|v| *v >= floor && *v < pinned)
        .collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_ordena_por_numero() {
        assert!(Version::new(4, 9) < Version::new(4, 10));
        assert!(Version::new(4, 20) < Version::new(5, 0));
        assert_eq!(Version::new(6, 13).to_string(), "6.13");
    }

    #[test]
    fn tags_de_release() {
        assert_eq!(Version::from_release_tag("v4.0"), Some(Version::new(4, 0)));
        assert_eq!(Version::from_release_tag("v6.13"), Some(Version::new(6, 13)));
        for t in ["v6.1-rc1", "v2.6.39", "v6.1^{}", "6.1", "v6.01", "v6.", "v.1", "v6.1.2"] {
            assert_eq!(Version::from_release_tag(t), None, "{t}");
        }
    }

    #[test]
    fn makefile_del_kernel() {
        let mk = "# SPDX\nVERSION = 7\nPATCHLEVEL = 2\nSUBLEVEL = 0\nEXTRAVERSION = -rc4\nNAME = Baby Opossum Posse\n";
        assert_eq!(from_makefile(mk), Some(Version::new(7, 2)));
        assert_eq!(from_makefile("VERSION = 7\n"), None);
    }

    #[test]
    fn releases_entre_el_piso_y_el_fijado() {
        let ls = "\
aaaa\trefs/tags/v3.19
bbbb\trefs/tags/v4.0
cccc\trefs/tags/v4.0^{}
dddd\trefs/tags/v4.10
eeee\trefs/tags/v4.9
ffff\trefs/tags/v4.10-rc1
0000\trefs/tags/v7.1
1111\trefs/tags/v7.2
2222\trefs/tags/v7.3
";
        let got = release_tags(ls, Version::new(4, 0), Version::new(7, 2));
        let want = [(4, 0), (4, 9), (4, 10), (7, 1)].map(|(a, b)| Version::new(a, b));
        assert_eq!(got, want);
    }
}
