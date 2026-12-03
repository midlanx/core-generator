//! midland-ir-since — desde qué versión de Linux existe cada ítem del IR.
//!
//! uso: midland-ir-since ENTRADA.json SALIDA.json --history DIR [--remote URL]
//!
//! Lee el IR juntado (el de midland-ir-merge) y escribe el mismo IR con `desde` en cada syscall, constante e ioctl que
//! entró al kernel después del piso de Midland (v4.0), y `disponibilidad` en la raíz. Sólo calcula lo que está en el IR:
//! lo que piden los manifiestos.
//!
//! La historia sale de un clon del espejo de GitHub del kernel en DIR (se crea si no está): el commit fijado (el
//! `kernel.rev` del IR) y un commit por release del piso al fijado, sin blobs; de cada uno se leen sólo la tabla de
//! syscalls de x86_64 y los headers de la UAPI (include/uapi y arch/x86/include/uapi), más los headers internos del
//! piso. El método está en since.rs.
mod cdefs;
mod git;
mod ir;
mod since;
mod tbl;
mod version;

use cdefs::Defs;
use since::{History, Snapshot};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Instant;
use version::Version;

/// Midland soporta Linux desde la v4.0 (William, 2026-12-02): lo que ya estaba ahí no lleva `desde`.
const FLOOR: Version = Version::new(4, 0);
const REMOTE: &str = "https://github.com/torvalds/linux.git";
/// Los headers de la UAPI de x86_64, donde se busca un ítem que se movió de header.
const UAPI_DIRS: [&str; 2] = ["include/uapi", "arch/x86/include/uapi"];
/// Los headers enteros del piso, para lo que en el piso estaba en un header interno y después pasó a la UAPI.
const FLOOR_DIRS: [&str; 2] = ["include", "arch/x86/include"];
/// Cuántos blobs se leen por cada `git cat-file --batch`: acota la memoria.
const CHUNK: usize = 2000;

fn main() -> ExitCode {
    match args().and_then(|a| run(&a)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FALLA: {e}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    input: String,
    output: String,
    history: PathBuf,
    remote: String,
}

fn args() -> Result<Args, String> {
    let usage = "uso: midland-ir-since ENTRADA.json SALIDA.json --history DIR [--remote URL]";
    let mut pos = Vec::new();
    let (mut history, mut remote) = (None, REMOTE.to_string());
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--history" => history = Some(PathBuf::from(it.next().ok_or(usage)?)),
            "--remote" => remote = it.next().ok_or(usage)?,
            _ if a.starts_with("--") => return Err(format!("opción desconocida `{a}`\n{usage}")),
            _ => pos.push(a),
        }
    }
    let [input, output]: [String; 2] = pos.try_into().map_err(|_| usage.to_string())?;
    Ok(Args {
        input,
        output,
        history: history.ok_or(usage)?,
        remote,
    })
}

fn run(a: &Args) -> Result<(), String> {
    let t0 = Instant::now();
    let mut ir: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&a.input).map_err(|e| format!("{}: {e}", a.input))?)
            .map_err(|e| format!("{}: IR inválido: {e}", a.input))?;
    if ir["schema"] != "midland-uapi/1" {
        return Err(format!("{}: schema del IR no soportado: {}", a.input, ir["schema"]));
    }
    let rev = ir["kernel"]["rev"]
        .as_str()
        .filter(|r| r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("el IR no trae el commit del kernel fijado (kernel.rev)")?
        .to_string();
    let (names, item_headers) = ir::requested(&ir)?;

    let repo = git::Repo::open_or_init(&a.history, &a.remote)?;
    let bytes0 = repo.pack_bytes()?;

    // El kernel fijado: su versión sale de su Makefile.
    let mut new_commits = repo.fetch_commits(&[], &rev)?;
    let mk = repo.ls_tree(&rev, &["Makefile"])?;
    let mk_oid = mk.get("Makefile").ok_or("el kernel fijado no tiene Makefile")?;
    fetch_missing(&repo, &[mk_oid.as_str()])?;
    let mk = repo.read_blobs(&[mk_oid.as_str()])?;
    let pinned = version::from_makefile(&String::from_utf8_lossy(&mk[mk_oid]))
        .ok_or("el Makefile del kernel fijado no dice VERSION y PATCHLEVEL")?;

    // Los releases del piso al fijado.
    let releases = version::release_tags(&repo.ls_remote_tags()?, FLOOR, pinned);
    if releases.first() != Some(&FLOOR) {
        return Err(format!("el espejo no tiene el tag del piso, v{FLOOR}"));
    }
    let tags: Vec<String> = releases.iter().map(|v| format!("v{v}")).collect();
    new_commits += repo.fetch_commits(&tags, &rev)?;
    let t_trees = t0.elapsed();

    // Qué archivos se leen de cada versión.
    let mut paths: Vec<&str> = UAPI_DIRS.to_vec();
    paths.extend(tbl::PATHS);
    paths.extend(item_headers.iter().map(String::as_str));
    let mut revs: Vec<(Version, String)> = releases.iter().zip(&tags).map(|(v, t)| (*v, t.clone())).collect();
    revs.push((pinned, rev.clone()));
    let mut trees = Vec::new();
    for (v, r) in &revs {
        trees.push((*v, repo.ls_tree(r, &paths)?));
    }
    let floor_tree = repo.ls_tree(&tags[0], &FLOOR_DIRS)?;

    let mut oids: BTreeSet<&str> = BTreeSet::new();
    for (_, t) in &trees {
        oids.extend(t.iter().filter(|(p, _)| wanted_path(p)).map(|(_, o)| o.as_str()));
    }
    oids.extend(
        floor_tree
            .iter()
            .filter(|(p, _)| p.ends_with(".h"))
            .map(|(_, o)| o.as_str()),
    );
    let oids: Vec<&str> = oids.into_iter().collect();
    let fetched = fetch_missing(&repo, &oids)?;
    let t_blobs = t0.elapsed();

    // Cada blob se lee y se parsea una vez, aunque esté en muchas versiones.
    let tbl_oids: HashSet<&str> = trees
        .iter()
        .flat_map(|(_, t)| tbl::PATHS.iter().filter_map(|p| t.get(*p).map(String::as_str)))
        .collect();
    let mut defs: HashMap<String, Rc<Defs>> = HashMap::new();
    let mut tables: HashMap<String, HashSet<String>> = HashMap::new();
    for chunk in oids.chunks(CHUNK) {
        for (oid, data) in repo.read_blobs(chunk)? {
            let text = String::from_utf8_lossy(&data);
            if tbl_oids.contains(oid.as_str()) {
                tables.insert(oid.clone(), tbl::syscalls_64(&text));
            }
            defs.insert(oid, Rc::new(cdefs::definitions(&text, |n| names.contains(n))));
        }
    }

    let mut snapshots = Vec::new();
    for (v, t) in &trees {
        let headers = t
            .iter()
            .filter(|(p, _)| p.ends_with(".h"))
            .map(|(p, o)| (p.clone(), defs[o].clone()))
            .collect();
        let table = tbl::PATHS
            .iter()
            .find_map(|p| t.get(*p))
            .ok_or(format!("v{v} no tiene syscall_64.tbl en {:?}", tbl::PATHS))?;
        snapshots.push(Snapshot::new(*v, headers, tables[table].clone()));
    }
    let mut floor = Defs::new();
    for (p, o) in &floor_tree {
        if p.ends_with(".h") {
            since::merge(&mut floor, &defs[o]);
        }
    }
    let history = History::new(snapshots, floor)?;
    let summary = ir::annotate(&mut ir, &history)?;

    std::fs::write(&a.output, serde_json::to_string_pretty(&ir).unwrap()).map_err(|e| format!("{}: {e}", a.output))?;
    let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
    println!(
        "==> desde: {} versiones (v{FLOOR} a v{} y el fijado, {pinned}), {} commits bajados ahora; {} blobs leídos, \
         {} bajados ahora; el clon pesa {:.1} MiB ({:.1} MiB bajados ahora); commits {:.1} s, blobs {:.1} s, \
         total {:.1} s",
        revs.len(),
        releases.last().unwrap(),
        new_commits,
        oids.len(),
        fetched,
        mib(repo.pack_bytes()?),
        mib(repo.pack_bytes()?.saturating_sub(bytes0)),
        t_trees.as_secs_f64(),
        (t_blobs - t_trees).as_secs_f64(),
        t0.elapsed().as_secs_f64(),
    );
    for (sec, n, total) in &summary.with_since {
        println!("    {sec}: {n} de {total} con `desde`");
    }
    if !summary.unprobed.is_empty() {
        println!(
            "    aviso: syscalls con `desde` y sin `sondeo` en el manifiesto: {}",
            summary.unprobed.join(", ")
        );
    }
    println!("==> IR con desde en {}", a.output);
    Ok(())
}

/// Lo que se lee de una versión: sus headers y su tabla de syscalls (no los Kbuild ni otros archivos de esas carpetas).
fn wanted_path(p: &str) -> bool {
    p.ends_with(".h") || tbl::PATHS.contains(&p)
}

/// Baja, en un solo pedido, los blobs de `oids` que no están en el clon. Devuelve cuántos bajó.
fn fetch_missing(repo: &git::Repo, oids: &[&str]) -> Result<usize, String> {
    let missing = repo.missing(oids)?;
    let m: Vec<&str> = missing.iter().map(String::as_str).collect();
    repo.fetch_blobs(&m)?;
    let still = repo.missing(&m)?;
    if !still.is_empty() {
        return Err(format!(
            "el espejo no mandó {} de los {} blobs pedidos",
            still.len(),
            m.len()
        ));
    }
    Ok(m.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(["-c", "tag.gpgsign=false", "-c", "init.defaultBranch=main"])
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Un commit con exactamente estos archivos (y el tag, si se da).
    fn commit(dir: &Path, files: &[(&str, &str)], tag: Option<&str>) {
        git(dir, &["rm", "-rq", "--ignore-unmatch", "."]);
        for (p, text) in files {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-qm", tag.unwrap_or("fijado")]);
        if let Some(t) = tag {
            git(dir, &["tag", t]);
        }
    }

    fn makefile(major: u32, minor: u32, extra: &str) -> String {
        format!("VERSION = {major}\nPATCHLEVEL = {minor}\nSUBLEVEL = 0\nEXTRAVERSION = {extra}\n")
    }

    /// De punta a punta contra un "kernel" de juguete en un repo local (file://, sin red): los tags, el commit fijado,
    /// el pedido de blobs de una vez y la lectura, como contra el espejo de GitHub.
    #[test]
    fn de_punta_a_punta_contra_un_repo_local() {
        let tmp = std::env::temp_dir().join(format!("midland-ir-since-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let src = tmp.join("linux");
        std::fs::create_dir_all(&src).unwrap();
        git(&src, &["init", "-q"]);
        git(&src, &["config", "uploadpack.allowFilter", "true"]);
        git(&src, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        const OLD_TBL: &str = "arch/x86/syscalls/syscall_64.tbl";
        const TBL: &str = "arch/x86/entry/syscalls/syscall_64.tbl";
        const H: &str = "include/uapi/linux/a.h";
        let m40 = makefile(4, 0, "");
        commit(
            &src,
            &[
                ("Makefile", &m40),
                (OLD_TBL, "0\tcommon\tread\tsys_read\n"),
                (H, "#define OLD 1\n"),
                (
                    "include/linux/internal.h",
                    "#define MOVED_IN 5 /* interno en el piso */\n",
                ),
                ("include/uapi/linux/Kbuild", "header-y += a.h\n"),
            ],
            Some("v4.0"),
        );
        let m41 = makefile(4, 1, "");
        let tbl41 = "0\tcommon\tread\tsys_read\n324\tcommon\tmembarrier\tsys_membarrier\n";
        commit(
            &src,
            &[("Makefile", &m41), (TBL, tbl41), (H, "#define OLD 1\n#define NEW 2\n")],
            Some("v4.1"),
        );
        commit(&src, &[("Makefile", &m41)], Some("v4.2-rc1"));
        let m42 = makefile(4, 2, "-rc4");
        let h42 = "#define OLD 1\n#define NEW 2\n#define MOVED_IN 5\nenum { LATE = 3 };\n";
        commit(&src, &[("Makefile", &m42), (TBL, tbl41), (H, h42)], None);
        let out = Command::new("git")
            .arg("-C")
            .arg(&src)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        let rev = String::from_utf8(out.stdout).unwrap().trim().to_string();
        // Un release posterior al fijado: no se lee.
        commit(&src, &[("Makefile", &makefile(4, 2, ""))], Some("v4.2"));

        let ir = json!({
            "schema": "midland-uapi/1",
            "kernel": {"rev": rev},
            "syscalls": [{"name": "read", "nr": 0}, {"name": "membarrier", "nr": 324}],
            "constants": [
                {"name": "OLD", "header": H}, {"name": "NEW", "header": H},
                {"name": "MOVED_IN", "header": H}, {"name": "LATE", "header": H},
            ],
            "ioctls": [],
            "types": [],
        });
        let input = tmp.join("in.json");
        std::fs::write(&input, ir.to_string()).unwrap();
        let a = Args {
            input: input.to_string_lossy().into_owned(),
            output: tmp.join("out.json").to_string_lossy().into_owned(),
            history: tmp.join("historia"),
            remote: format!("file://{}", src.display()),
        };
        // Dos veces: la segunda, con todo ya en el clon, tiene que dar lo mismo.
        for _ in 0..2 {
            run(&a).unwrap();
            let out: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a.output).unwrap()).unwrap();
            let since = |sec: &str, i: usize| out[sec][i].get("desde").cloned();
            assert_eq!(since("syscalls", 0), None);
            assert_eq!(since("syscalls", 1), Some(json!("4.1")));
            assert_eq!(since("constants", 0), None);
            assert_eq!(since("constants", 1), Some(json!("4.1")));
            assert_eq!(since("constants", 2), None, "en el piso estaba en un header interno");
            assert_eq!(since("constants", 3), Some(json!("4.2")), "nuevo en el kernel fijado");
            assert_eq!(
                out["disponibilidad"],
                json!({"piso": "4.0", "versiones": ["4.0", "4.1", "4.2"]})
            );
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn solo_headers_y_la_tabla() {
        assert!(wanted_path("include/uapi/linux/fs.h"));
        assert!(wanted_path("arch/x86/syscalls/syscall_64.tbl"));
        assert!(!wanted_path("include/uapi/linux/Kbuild"));
        assert!(!wanted_path("arch/x86/entry/syscalls/syscall_32.tbl"));
    }
}
