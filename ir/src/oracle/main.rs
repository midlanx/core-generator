//! midland-ir-oracle: compara el IR con los headers de la UAPI en C.
//!
//! uso: midland-ir-oracle IR.json INCLUDE --modo MODO --tu TU --excepciones ARCHIVO --libc DIR --bitfields N [--clang CLANG] [--sabotaje]
//!   IR.json          UAPI.merged.json
//!   INCLUDE          el `include/` de los headers de la UAPI (`make headers_install`, UAPI.headers.tar.zst)
//!   --modo MODO      c23, c++17 o c++23
//!   --tu TU          dónde escribe el TU que compila (queda ahí, para mirarlo)
//!   --libc DIR       lo mínimo de libc que piden esos headers (stubs/: sys/time.h…); los headers de la UAPI en
//!                    contexto de usuario incluyen `<sys/time.h>`, y el oráculo compila sin libc
//!   --excepciones F  las diferencias conocidas (excepciones.rs: una por línea, con su porqué)
//!   --bitfields N    cuántos campos bitfield tiene el IR. clang no admite `offsetof` ni `sizeof` de un bitfield, así que
//!                    no se pueden comprobar: el oráculo los lista uno por uno y falla si no son N (si el IR cambia,
//!                    se revisan y se cambia el número)
//!   --clang CLANG    el compilador (por omisión `clang`)
//!   --sabotaje       altera una constante, un tamaño y un offset del IR. Es la prueba del oráculo: sale con 0 sólo si
//!                    vio fallar a los tres y a ningún otro ítem; con 3 si no los vio como se esperaba (entonces el
//!                    oráculo no sirve); con 1 si falló por otra cosa, y con otro código si se cayó.
//!
//! Sale con 0 si el IR y los headers coinciden salvo por las excepciones, y con 1 si no: una diferencia sin
//! excepción, una excepción que ya no falla o una de un ítem que no está.
//!
//! De cada ítem comprueba, con `static_assert` en un TU de clang (`-fsyntax-only`, sin libc): el valor de cada
//! constante (y, en C, si es un `#define`, su tamaño y signo), el valor de cada ioctl, `__NR_x == nr` de cada syscall,
//! y de cada tipo UAPI con nombre `sizeof` y `__alignof__`, y de cada campo (también los de los tipos anónimos, a
//! través de su padre) el `__builtin_offsetof`, el `sizeof` y, en un entero, el signo.
mod clang;
mod excepciones;
mod plan;

use excepciones::Exceptions;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::{env, fs, process::ExitCode};

/// El código de salida de `--sabotaje` cuando el oráculo no vio lo que se le sabotó (0 es verlo; 1, un error).
const SABOTAGE_NOT_SEEN: u8 = 3;

fn die(msg: impl AsRef<str>) -> ! {
    eprintln!("FALLA: {}", msg.as_ref());
    std::process::exit(1);
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Verdict {
    /// Ítems que fallan y no tienen excepción.
    unexpected: BTreeSet<String>,
    /// Excepciones de este modo que no fallan.
    passing: BTreeSet<String>,
    /// Excepciones de este modo cuyo ítem no está en lo que se compara.
    absent: BTreeSet<String>,
    /// Ítems que fallan y tienen excepción.
    excepted: BTreeSet<String>,
}

fn judge(ids: &BTreeSet<&str>, failed: &BTreeSet<String>, ex: &Exceptions, mode: &str) -> Verdict {
    let mut v = Verdict::default();
    for id in failed {
        if ex.get(id).is_some_and(|e| e.modes.iter().any(|m| m == mode)) {
            v.excepted.insert(id.clone());
        } else {
            v.unexpected.insert(id.clone());
        }
    }
    for (id, e) in ex {
        if !e.modes.iter().any(|m| m == mode) {
            continue;
        }
        if !ids.contains(id.as_str()) {
            v.absent.insert(id.clone());
        } else if !failed.contains(id) {
            v.passing.insert(id.clone());
        }
    }
    v
}

struct Args {
    ir: String,
    include: PathBuf,
    stubs: PathBuf,
    mode: String,
    tu: PathBuf,
    exceptions: String,
    clang: String,
    sabotage: bool,
    bitfields: usize,
}

fn args() -> Args {
    let a: Vec<String> = env::args().collect();
    let usage = "uso: midland-ir-oracle IR.json INCLUDE --modo MODO --tu TU --excepciones ARCHIVO --libc DIR --bitfields N [--clang CLANG] [--sabotaje]";
    let (mut pos, mut mode, mut tu, mut ex, mut stubs, mut clang, mut sabotage, mut bitfields) =
        (vec![], None, None, None, None, "clang".to_string(), false, None);
    let mut k = 1;
    while k < a.len() {
        let val = |k: &mut usize| {
            *k += 1;
            a.get(*k).cloned().unwrap_or_else(|| {
                eprintln!("{usage}");
                std::process::exit(2)
            })
        };
        match a[k].as_str() {
            "--modo" => mode = Some(val(&mut k)),
            "--tu" => tu = Some(val(&mut k)),
            "--excepciones" => ex = Some(val(&mut k)),
            "--libc" => stubs = Some(val(&mut k)),
            "--clang" => clang = val(&mut k),
            "--bitfields" => bitfields = val(&mut k).parse::<usize>().ok().or_else(|| die_usage(usage)),
            "--sabotaje" => sabotage = true,
            o if o.starts_with("--") => {
                eprintln!("opción desconocida {o}\n{usage}");
                std::process::exit(2);
            }
            _ => pos.push(a[k].clone()),
        }
        k += 1;
    }
    let (Some(mode), Some(tu), Some(exceptions), Some(stubs), Some(bitfields), [ir, include]) =
        (mode, tu, ex, stubs, bitfields, &pos[..])
    else {
        eprintln!("{usage}");
        std::process::exit(2);
    };
    Args {
        ir: ir.clone(),
        include: include.into(),
        stubs: stubs.into(),
        mode,
        tu: tu.into(),
        exceptions,
        clang,
        sabotage,
        bitfields,
    }
}

fn die_usage<T>(usage: &str) -> T {
    eprintln!("{usage}");
    std::process::exit(2)
}

fn main() -> ExitCode {
    run(&args())
}

fn run(a: &Args) -> ExitCode {
    let mut ir: Value =
        serde_json::from_str(&fs::read_to_string(&a.ir).unwrap_or_else(|e| die(format!("{}: {e}", a.ir))))
            .unwrap_or_else(|e| die(format!("{}: IR inválido: {e}", a.ir)));
    if ir["schema"] != "midland-uapi/1" {
        die(format!("schema del IR no soportado: {}", ir["schema"]));
    }
    if !a.include.join("linux/types.h").is_file() {
        die(format!(
            "{} no tiene linux/types.h: no es el include/ de headers_install",
            a.include.display()
        ));
    }
    let ex = excepciones::parse(
        &fs::read_to_string(&a.exceptions).unwrap_or_else(|e| die(format!("{}: {e}", a.exceptions))),
    )
    .unwrap_or_else(|e| die(e));
    let sabotaged = if a.sabotage {
        plan::sabotage(&mut ir).unwrap_or_else(|e| die(e))
    } else {
        vec![]
    };

    let p = plan::plan(&ir, a.mode == "c23").unwrap_or_else(|e| die(e));
    let (tu, lines) = plan::render(&p);
    if let Some(d) = a.tu.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(d).unwrap_or_else(|e| die(format!("{}: {e}", d.display())));
    }
    fs::write(&a.tu, &tu).unwrap_or_else(|e| die(format!("{}: {e}", a.tu.display())));
    let out = clang::run(&a.clang, &a.mode, &a.include, &a.stubs, &a.tu, &lines).unwrap_or_else(|e| die(e));
    let v = judge(&p.ids(), &out.failed, &ex, &a.mode);

    println!(
        "oráculo {}: {} constantes ({} enumeradores), {} ioctls, {} syscalls, {} tipos con nombre y {} anónimos \
         ({} campos, {} bitfields sin comprobar): {} aserciones en {} headers; {} excepciones aplicadas",
        a.mode,
        p.constants,
        p.enumerators,
        p.ioctls,
        p.syscalls,
        p.types,
        p.anonymous,
        p.fields,
        p.bitfields.len(),
        p.asserts.len(),
        p.includes.len(),
        v.excepted.len()
    );
    for (why, n) in &p.skipped {
        println!("  saltados: {n} {why}");
    }
    if !a.sabotage {
        for b in &p.bitfields {
            println!("  sin comprobar: {}: {}", b.id, b.why);
        }
        for id in &v.excepted {
            println!("  excepción: {id}: {}", ex[id].why);
        }
    }

    if a.sabotage {
        let want: BTreeSet<String> = sabotaged.into_iter().collect();
        if v.unexpected == want && out.other.is_empty() {
            println!(
                "el oráculo vio el sabotaje, exactamente: {}",
                want.iter().cloned().collect::<Vec<_>>().join(", ")
            );
            return ExitCode::SUCCESS;
        }
        eprintln!(
            "FALLA: el oráculo no vio el sabotaje como se esperaba. Esperaba: {want:?}. Vio: {:?}. Otros errores: {}",
            v.unexpected,
            out.other.len()
        );
        return ExitCode::from(SABOTAGE_NOT_SEEN);
    }

    let mut bad = 0;
    if p.bitfields.len() != a.bitfields {
        eprintln!(
            "BITFIELDS: el IR tiene {} y se esperaban {} (--bitfields): hay que revisar los nuevos y cambiar el número",
            p.bitfields.len(),
            a.bitfields
        );
        bad += 1;
    }
    for l in &out.other {
        eprintln!("ERROR de compilación fuera de las aserciones: {l}");
        bad += 1;
    }
    for id in &v.unexpected {
        eprintln!("DIFIERE {id}: {}", out.messages.get(id).map_or("", String::as_str));
        bad += 1;
    }
    for id in &v.passing {
        eprintln!(
            "EXCEPCIÓN SOBRANTE {id} (línea {}): ya no falla, hay que borrarla de {}",
            ex[id].line, a.exceptions
        );
        bad += 1;
    }
    for id in &v.absent {
        eprintln!(
            "EXCEPCIÓN SIN ÍTEM {id} (línea {}): el IR no tiene ese ítem, hay que borrarla",
            ex[id].line
        );
        bad += 1;
    }
    if bad > 0 {
        eprintln!("{bad} problemas; el TU está en {}", a.tu.display());
        return ExitCode::from(1);
    }
    println!("sin diferencias salvo las {} excepciones", v.excepted.len());
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_veredicto_separa_diferencias_excepciones_y_sobrantes() {
        let ex = excepciones::parse(
            "* const A -- a\nc23 const B -- b\n* const C -- c\n* const D -- d\nc++17 const E -- e\n",
        )
        .unwrap();
        let ids: BTreeSet<&str> = ["const A", "const B", "const C", "const F", "const E"].into();
        let v = judge(&ids, &set(&["const A", "const F", "const E"]), &ex, "c23");
        assert_eq!(v.excepted, set(&["const A"]));
        assert_eq!(v.unexpected, set(&["const F", "const E"]));
        assert_eq!(v.passing, set(&["const B", "const C"]));
        assert_eq!(v.absent, set(&["const D"]));
    }

    #[test]
    fn sin_diferencias_ni_excepciones_no_hay_nada() {
        let ids: BTreeSet<&str> = ["const A"].into();
        assert_eq!(judge(&ids, &set(&[]), &Exceptions::new(), "c23"), Verdict::default());
    }

    #[test]
    fn el_oraculo_de_punta_a_punta_con_un_clang_de_mentira() {
        let dir = env::temp_dir().join(format!("oracle-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("inc/linux")).unwrap();
        fs::write(dir.join("inc/linux/types.h"), "").unwrap();
        let ir = plan::tests::ir_chico();
        fs::write(
            dir.join("ir.json"),
            format!("{{\"schema\":\"midland-uapi/1\",{}", &ir.to_string()[1..]),
        )
        .unwrap();
        fs::write(dir.join("ex.txt"), "").unwrap();
        // Un "clang" que acepta todo: sin errores, sin diferencias.
        let fake = dir.join("clang-ok.sh");
        fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&fake)
            .status()
            .unwrap();
        let p = plan::plan(&ir, true).unwrap();
        let (tu, lines) = plan::render(&p);
        let tup = dir.join("tu.c");
        fs::write(&tup, tu).unwrap();
        let o = clang::run(fake.to_str().unwrap(), "c23", &dir.join("inc"), &dir, &tup, &lines).unwrap();
        assert!(o.failed.is_empty() && o.other.is_empty());
        // Un "clang" que falla en la línea de FUTEX_WAKE: el ítem queda como diferencia.
        let (n, _) = lines.iter().find(|(_, id)| *id == "const FUTEX_WAKE").unwrap();
        let bad = dir.join("clang-bad.sh");
        fs::write(
            &bad,
            format!(
                "#!/bin/sh\necho \"{}:{n}:1: error: static assertion failed\" >&2\nexit 1\n",
                tup.display()
            ),
        )
        .unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&bad)
            .status()
            .unwrap();
        let o = clang::run(bad.to_str().unwrap(), "c23", &dir.join("inc"), &dir, &tup, &lines).unwrap();
        assert_eq!(o.failed, set(&["const FUTEX_WAKE"]));
        // Un clang que sale con error pero sin ninguno que se entienda: falla ruidoso, no pasa por bueno.
        let nada = dir.join("clang-nada.sh");
        fs::write(&nada, "#!/bin/sh\necho roto >&2\nexit 1\n").unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&nada)
            .status()
            .unwrap();
        assert!(clang::run(nada.to_str().unwrap(), "c23", &dir.join("inc"), &dir, &tup, &lines).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Corre `run` con `--sabotaje` sobre el IR chico y un "clang" que falla, con un error de aserción, en las líneas
    /// de los ítems `fallan` (de los ids del plan sabotado); devuelve el código de salida.
    fn sabotaje_con(nombre: &str, fallan: &[&str]) -> String {
        let dir = env::temp_dir().join(format!("oracle-sabotaje-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("inc/linux")).unwrap();
        fs::write(dir.join("inc/linux/types.h"), "").unwrap();
        let ir = plan::tests::ir_chico();
        fs::write(
            dir.join("ir.json"),
            format!("{{\"schema\":\"midland-uapi/1\",{}", &ir.to_string()[1..]),
        )
        .unwrap();
        fs::write(dir.join("ex.txt"), "").unwrap();
        let mut sab = ir;
        plan::sabotage(&mut sab).unwrap();
        let (_, lines) = plan::render(&plan::plan(&sab, true).unwrap());
        let tu = dir.join("tu.c");
        let mut script = String::from("#!/bin/sh\n");
        for (n, id) in &lines {
            if fallan.contains(&id.as_str()) {
                script += &format!("echo \"{}:{n}:1: error: static assertion failed\" >&2\n", tu.display());
            }
        }
        script += "exit 1\n";
        let fake = dir.join("clang.sh");
        fs::write(&fake, script).unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&fake)
            .status()
            .unwrap();
        let a = Args {
            ir: dir.join("ir.json").to_string_lossy().into_owned(),
            include: dir.join("inc"),
            stubs: dir.clone(),
            mode: "c23".to_string(),
            tu,
            exceptions: dir.join("ex.txt").to_string_lossy().into_owned(),
            clang: fake.to_string_lossy().into_owned(),
            sabotage: true,
            bitfields: 0,
        };
        let code = format!("{:?}", run(&a));
        let _ = fs::remove_dir_all(&dir);
        code
    }

    #[test]
    fn el_sabotaje_sale_con_0_solo_si_vio_exactamente_los_tres() {
        let tres = ["const FUTEX_WAKE", "type inotify_event", "field epoll_event.data"];
        assert!(sabotaje_con("ok", &tres).contains("(0)"), "vio los tres");
        // Que vea sólo dos, o que vea un ítem de más, no es verlo: sale con SABOTAGE_NOT_SEEN (3), no con 0.
        assert!(sabotaje_con("dos", &tres[..2]).contains("(3)"));
        assert!(sabotaje_con("de-mas", &[tres[0], tres[1], tres[2], "syscall read"]).contains("(3)"));
    }
}
