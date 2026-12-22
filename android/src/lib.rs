use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
mod archivo;
mod puente;
mod traslado;
static QUERY: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static DONE: AtomicU64 = AtomicU64::new(0);
fn check() -> Result<()> {
    ensure!(!STOP.load(Relaxed), "Operación cancelada");
    Ok(())
}
fn valid(p: &Path) -> Result<()> {
    ensure!(
        p.is_absolute() && !p.components().any(|c| c == std::path::Component::ParentDir),
        "Ruta inválida"
    );
    for a in p.ancestors() {
        if a.starts_with("/storage")
            && a.parent()
                .and_then(Path::file_name)
                .is_some_and(|v| v.eq_ignore_ascii_case("Android"))
        {
            ensure!(
                !a.file_name().is_some_and(
                    |v| v.eq_ignore_ascii_case("data") || v.eq_ignore_ascii_case("obb")
                ),
                "Carpeta restringida por Android"
            );
        }
        if let Ok(m) = a.symlink_metadata() {
            ensure!(!m.is_symlink(), "Enlace no permitido")
        }
    }
    Ok(())
}
fn walk(p: &Path, f: &mut impl FnMut(&Path) -> Result<()>) -> Result<()> {
    check()?;
    valid(p)?;
    f(p)?;
    if p.is_dir() {
        for e in p.read_dir()? {
            walk(&e?.path(), f)?
        }
    }
    Ok(())
}
fn copy(p: &Path, q: &Path) -> Result<()> {
    let mut dirs = vec![];
    walk(p, &mut |a| {
        let b = if p == a {
            q.to_owned()
        } else {
            q.join(a.strip_prefix(p)?)
        };
        if a.is_dir() {
            fs::create_dir(&b)?;
            dirs.push((b, a.metadata()?.modified()?));
            return Ok(());
        }
        ensure!(a.is_file(), "Tipo no compatible");
        let mut src = File::open(a)?;
        let mut dst = File::create_new(&b)?;
        let mut buf = vec![0; 262144];
        loop {
            check()?;
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])?;
            DONE.fetch_add(n as u64, Relaxed);
        }
        dst.set_modified(src.metadata()?.modified()?)?;
        dst.sync_all()?;
        drop(dst);
        let mut orig = File::open(a)?;
        let mut out = File::open(b)?;
        ensure!(
            orig.metadata()?.len() == out.metadata()?.len(),
            "Tamaño incorrecto"
        );
        let mut other = buf.clone();
        loop {
            check()?;
            let n = orig.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.read_exact(&mut other[..n])?;
            ensure!(buf[..n] == other[..n], "Verificación fallida")
        }
        Ok(())
    })?;
    for (dir, time) in dirs.into_iter().rev() {
        File::open(dir)?.set_modified(time)?;
    }
    Ok(())
}
struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn rename(a: &Path, b: &Path, flag: i32) -> std::io::Result<()> {
    use std::ffi::CString;
    let x = CString::new(a.as_os_str().as_encoded_bytes())?;
    let y = CString::new(b.as_os_str().as_encoded_bytes())?;

    if unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            x.as_ptr(),
            libc::AT_FDCWD,
            y.as_ptr(),
            flag,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
type Rename = dyn Fn(&Path, &Path, i32) -> std::io::Result<()>;
fn unsupported(e: &std::io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)
    )
}
fn exclusive(a: &Path, b: &Path, r: &Rename) -> std::io::Result<()> {
    match r(a, b, 1) {
        Err(e) if unsupported(&e) => {
            // Reserve the target name exclusively on filesystems without RENAME_NOREPLACE.
            let dir = a.is_dir();
            if dir {
                fs::create_dir(b)?
            } else {
                File::create_new(b)?;
            }
            if let Err(e) = fs::rename(a, b) {
                let _ = if dir {
                    fs::remove_dir(b)
                } else {
                    fs::remove_file(b)
                };
                return Err(e);
            }
            Ok(())
        }
        result => result,
    }
}
fn publish(a: &Path, b: &Path, replace: bool) -> Result<()> {
    #[cfg(test)]
    if a.ends_with("simular-exdev") {
        return Err(std::io::Error::from_raw_os_error(libc::EXDEV).into());
    }
    publish_with(a, b, replace, &rename)
}
fn publish_with(a: &Path, b: &Path, replace: bool, r: &Rename) -> Result<()> {
    if !replace {
        return Ok(exclusive(a, b, r)?);
    }
    match r(a, b, 2) {
        Err(e) if unsupported(&e) => {}
        result => return Ok(result?),
    }
    // Keep the backup outside Stage so the original survives if recovery also fails.
    let backup = b.with_file_name(format!(
        ".rescate-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    exclusive(b, &backup, r)?;
    if let Err(e) = exclusive(a, b, r) {
        if let Err(err) = exclusive(&backup, b, r) {
            bail!("{e}. Anterior en {} ({err})", backup.display())
        }
        return Err(e.into());
    }
    if backup.is_dir() {
        fs::remove_dir_all(backup)?
    } else {
        fs::remove_file(backup)?
    }
    Ok(())
}
fn run(args: Vec<String>) -> Result<Value> {
    let [op, s, d, policy] = args.as_slice() else {
        bail!("Solicitud inválida")
    };
    let p = Path::new(s);
    valid(p)?;
    let live = op.starts_with("searchLive");
    let revision = QUERY.load(Relaxed);
    if !live {
        check()?;
    }
    if op == "list" {
        return archivo::list(p);
    }
    if op.starts_with("search") {
        let mut dirs = vec![p.to_owned()];
        let mut hits = vec![];
        let pattern = d.to_lowercase();
        while let Some(dir) = dirs.pop() {
            let Ok(items) = dir.read_dir() else { continue };
            for item in items.flatten() {
                if live {
                    ensure!(QUERY.load(Relaxed) == revision, "Búsqueda cancelada");
                } else {
                    check()?;
                }
                let path = item.path();
                let name = item.file_name().to_string_lossy().into_owned();
                if name.eq_ignore_ascii_case(".Carpetas-Papelera")
                    || (!op.ends_with("All") && name.starts_with('.'))
                    || valid(&path).is_err()
                {
                    continue;
                }
                if name.to_lowercase().contains(&pattern) {
                    hits.push(path.clone())
                }
                if path.is_dir() {
                    dirs.push(path)
                }
            }
        }
        return Ok(json!(hits));
    }
    if op == "size" {
        let mut bytes = 0;
        walk(p, &mut |a| {
            if a.is_file() {
                bytes += a.metadata()?.len()
            }
            Ok(())
        })?;
        return Ok(json!(bytes));
    }
    if op == "delete" {
        traslado::borrar(p)?;
        return Ok(json!(true));
    }
    let mut q = PathBuf::from(d);
    valid(&q)?;
    let parent = q.parent().unwrap().to_owned();
    let conflict = q.try_exists()?;
    if conflict && policy.is_empty() {
        return Ok(json!("conflict"));
    }
    if conflict && policy == "both" {
        q = parent.join(rf_core::freedesktop_trash::unique_name(
            q.file_name().unwrap().to_str().unwrap(),
            &|n| parent.join(n).symlink_metadata().is_ok(),
        ));
    }
    let replace = conflict && policy == "replace";
    let src = p.canonicalize()?;
    let dst = parent.canonicalize()?.join(q.file_name().unwrap());
    if op != "mkdir" {
        ensure!(
            !dst.starts_with(&src) && !src.starts_with(&dst),
            "Origen y destino se solapan"
        );
        if replace {
            use std::os::unix::fs::MetadataExt;
            let (a, b) = (p.metadata()?, q.metadata()?);
            ensure!(
                (a.dev(), a.ino()) != (b.dev(), b.ino()),
                "Es el mismo archivo"
            )
        }
    }
    let moving = op == "move";
    if p.is_dir() && op != "mkdir" {
        use std::os::unix::fs::MetadataExt;
        let m = p.metadata()?;
        for dir in parent.ancestors() {
            if let Ok(a) = dir.metadata() {
                ensure!(
                    (a.dev(), a.ino()) != (m.dev(), m.ino()),
                    "La carpeta contiene el destino"
                );
            }
        }
    }
    if moving && !replace {
        match publish(p, &q, false) {
            Ok(()) => return Ok(json!(q)),
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .and_then(|e| e.raw_os_error())
                    == Some(libc::EXDEV) => {}
            Err(e) => return Err(e),
        }
    }
    let inventory = if moving {
        Some(traslado::Inventario::leer(p)?)
    } else {
        None
    };
    let tmp = parent.join(format!(
        ".carpetas-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&tmp)?;
    let stage = Stage(tmp);
    let part = stage.0.join("datos");
    match op.as_str() {
        "mkdir" => fs::create_dir(&part)?,
        "copy" | "move" => copy(p, &part)?,
        x if x.starts_with("partial:") => archivo::partial(p, &part, &x[8..])?,
        _ => archivo::make(op, p, &part)?,
    }
    check()?;
    if let Some(i) = &inventory {
        i.verificar()?;
    }
    // Moving into a new parent can overwrite the root directory's mtime, so restore it afterward.
    let root_time = if matches!(op.as_str(), "copy" | "move") && part.is_dir() {
        Some((File::open(&part)?, p.metadata()?.modified()?))
    } else {
        None
    };
    publish(&part, &q, replace)?;
    if let Some((dir, time)) = root_time {
        dir.set_modified(time)?;
    }
    if let Some(i) = inventory {
        i.retirar()?
    }
    Ok(json!(q))
}
#[cfg(test)]
mod tests;
