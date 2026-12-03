//! El clon de la historia del kernel: un repo de git con un commit por release (`--depth 1`) y sin blobs
//! (`--filter=blob:none`), del espejo de GitHub (git.kernel.org no soporta `--filter`). Los árboles de los tags se
//! bajan enteros (son chicos); los blobs, sólo los que se van a leer, todos en un solo pedido.
//!
//! Todo git corre con `GIT_NO_LAZY_FETCH=1`, salvo los `fetch` explícitos: si algo pidiera un blob que no se bajó, git
//! falla en lugar de bajarlo de a uno en silencio (un pedido por blob tarda minutos).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// Abre el clon en `dir`, o lo crea vacío, con `remote` como origin y promisor (blob:none).
    pub fn open_or_init(dir: &Path, remote: &str) -> Result<Self, String> {
        let repo = Repo { dir: dir.to_path_buf() };
        if !dir.join(".git").is_dir() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            repo.git(&["init", "-q"], None)?;
        }
        for (k, v) in [
            ("remote.origin.url", remote),
            ("remote.origin.promisor", "true"),
            ("remote.origin.partialclonefilter", "blob:none"),
        ] {
            repo.git(&["config", k, v], None)?;
        }
        Ok(repo)
    }

    fn command(&self, args: &[&str], lazy_ok: bool) -> Command {
        let mut c = Command::new("git");
        c.arg("-C").arg(&self.dir).args(args);
        if !lazy_ok {
            c.env("GIT_NO_LAZY_FETCH", "1");
        }
        c
    }

    fn run(&self, mut c: Command, input: Option<&[u8]>, what: &str) -> Result<Vec<u8>, String> {
        c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("git {what}: {e}"))?;
        if let Some(data) = input {
            let mut stdin = child.stdin.take().unwrap();
            let data = data.to_vec();
            // En otro hilo: con mucha entrada y mucha salida, escribir todo antes de leer se traba.
            let w = std::thread::spawn(move || stdin.write_all(&data));
            let out = child.wait_with_output().map_err(|e| format!("git {what}: {e}"))?;
            w.join()
                .map_err(|_| format!("git {what}: falló la escritura"))?
                .map_err(|e| format!("git {what}: {e}"))?;
            return check(out, what);
        }
        check(child.wait_with_output().map_err(|e| format!("git {what}: {e}"))?, what)
    }

    fn git(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        self.run(self.command(args, false), input, &args.join(" "))
    }

    /// Los tags del espejo (`git ls-remote --tags origin`).
    pub fn ls_remote_tags(&self) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.git(&["ls-remote", "--tags", "origin", "refs/tags/v*"], None)?).into_owned())
    }

    /// Si el clon ya tiene el commit `rev` (un sha o un tag).
    fn has_commit(&self, rev: &str) -> bool {
        self.git(&["cat-file", "-e", &format!("{rev}^{{commit}}")], None)
            .is_ok()
    }

    /// Baja los commits (`--depth 1`) y sus árboles, sin blobs: los tags (`vX.Y`) y el commit `sha` que el clon no
    /// tenga todavía. Devuelve cuántos bajó: con todo ya en el clon no hay red.
    pub fn fetch_commits(&self, tags: &[String], sha: &str) -> Result<usize, String> {
        let mut specs: Vec<String> = tags
            .iter()
            .filter(|t| !self.has_commit(&format!("refs/tags/{t}")))
            .map(|t| format!("+refs/tags/{t}:refs/tags/{t}"))
            .collect();
        if !self.has_commit(sha) {
            specs.push(sha.to_string());
        }
        if specs.is_empty() {
            return Ok(0);
        }
        let mut args = vec![
            "fetch",
            "-q",
            "--depth",
            "1",
            "--filter=blob:none",
            "--no-tags",
            "origin",
        ];
        args.extend(specs.iter().map(String::as_str));
        self.run(self.command(&args, true), None, "fetch de los commits")?;
        Ok(specs.len())
    }

    /// Los archivos de `rev` bajo `paths`: ruta → blob.
    pub fn ls_tree(&self, rev: &str, paths: &[&str]) -> Result<HashMap<String, String>, String> {
        let mut args = vec!["ls-tree", "-r", "-z", rev, "--"];
        args.extend(paths);
        Ok(parse_ls_tree(&self.git(&args, None)?))
    }

    /// De `oids`, los que no están en el clon.
    pub fn missing(&self, oids: &[&str]) -> Result<Vec<String>, String> {
        if oids.is_empty() {
            return Ok(Vec::new());
        }
        let out = self.git(&["cat-file", "--batch-check"], Some(lines(oids).as_bytes()))?;
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| l.strip_suffix(" missing").map(str::to_string))
            .collect())
    }

    /// Baja los blobs `oids`, en un solo pedido: lo que hace git cuando le faltan objetos de un promisor, pero de una
    /// vez y no de a uno.
    pub fn fetch_blobs(&self, oids: &[&str]) -> Result<(), String> {
        if oids.is_empty() {
            return Ok(());
        }
        let args = [
            "-c",
            "fetch.negotiationAlgorithm=noop",
            "fetch",
            "-q",
            "origin",
            "--no-tags",
            "--no-write-fetch-head",
            "--recurse-submodules=no",
            "--filter=blob:none",
            "--stdin",
        ];
        self.run(
            self.command(&args, true),
            Some(lines(oids).as_bytes()),
            "fetch de los blobs",
        )
        .map(drop)
    }

    /// El contenido de los blobs `oids` (`git cat-file --batch`).
    pub fn read_blobs(&self, oids: &[&str]) -> Result<HashMap<String, Vec<u8>>, String> {
        parse_cat_file_batch(&self.git(&["cat-file", "--batch"], Some(lines(oids).as_bytes()))?)
    }

    /// Lo que ocupan los packs del clon, en bytes (`git count-objects -v`): para medir cuánto se bajó.
    pub fn pack_bytes(&self) -> Result<u64, String> {
        let out = String::from_utf8_lossy(&self.git(&["count-objects", "-v"], None)?).into_owned();
        Ok(out
            .lines()
            .find_map(|l| l.strip_prefix("size-pack: ")?.trim().parse::<u64>().ok())
            .unwrap_or(0)
            * 1024)
    }
}

fn check(out: std::process::Output, what: &str) -> Result<Vec<u8>, String> {
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("git {what}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn lines(oids: &[&str]) -> String {
    let mut s = oids.join("\n");
    s.push('\n');
    s
}

/// La salida de `git ls-tree -r -z`: `<modo> blob <oid>\t<ruta>\0`. Sólo los blobs (no los submódulos).
pub fn parse_ls_tree(out: &[u8]) -> HashMap<String, String> {
    out.split(|b| *b == 0)
        .filter_map(|rec| {
            let rec = std::str::from_utf8(rec).ok()?;
            let (meta, path) = rec.split_once('\t')?;
            let mut m = meta.split(' ');
            let (_mode, kind, oid) = (m.next()?, m.next()?, m.next()?);
            (kind == "blob").then(|| (path.to_string(), oid.to_string()))
        })
        .collect()
}

/// La salida de `git cat-file --batch`: por cada objeto `<oid> <tipo> <tamaño>\n<contenido>\n`. Un objeto que falta
/// (`<oid> missing`) es un error: se bajaron antes todos los que se leen.
pub fn parse_cat_file_batch(out: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut blobs = HashMap::new();
    let mut i = 0;
    while i < out.len() {
        let nl = out[i..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("cat-file: cabecera sin fin de línea")?
            + i;
        let header = std::str::from_utf8(&out[i..nl]).map_err(|_| "cat-file: cabecera inválida")?;
        let w: Vec<&str> = header.split(' ').collect();
        if w.len() != 3 {
            return Err(format!("cat-file: `{header}`: falta el objeto en el clon"));
        }
        let size: usize = w[2]
            .parse()
            .map_err(|_| format!("cat-file: tamaño inválido en `{header}`"))?;
        let start = nl + 1;
        let end = start + size;
        if end >= out.len() || out[end] != b'\n' {
            return Err(format!("cat-file: `{header}`: contenido cortado"));
        }
        blobs.insert(w[0].to_string(), out[start..end].to_vec());
        i = end + 1;
    }
    Ok(blobs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ls_tree_solo_blobs() {
        let out =
            b"100644 blob aaaa\tinclude/uapi/linux/a.h\x00160000 commit bbbb\tsub\x00100644 blob cccc\tcon espacio.h\x00";
        let m = parse_ls_tree(out);
        assert_eq!(m.len(), 2);
        assert_eq!(m["include/uapi/linux/a.h"], "aaaa");
        assert_eq!(m["con espacio.h"], "cccc");
    }

    #[test]
    fn cat_file_batch() {
        let out = b"aaaa blob 3\nx\ny\nbbbb blob 0\n\n";
        let m = parse_cat_file_batch(out).unwrap();
        assert_eq!(m["aaaa"], b"x\ny");
        assert_eq!(m["bbbb"], b"");
    }

    #[test]
    fn cat_file_batch_con_un_objeto_que_falta() {
        let e = parse_cat_file_batch(b"aaaa missing\n").unwrap_err();
        assert!(e.contains("falta el objeto"), "{e}");
        assert!(
            parse_cat_file_batch(b"aaaa blob 10\nxy\n")
                .unwrap_err()
                .contains("cortado")
        );
    }
}
