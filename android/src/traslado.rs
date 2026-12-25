// Re-verify the full source inventory before removing anything so concurrent edits are not lost.
// Delete verified entries bottom-up (leaves before parent directories).
use super::*;
use std::os::unix::fs::MetadataExt;
#[derive(PartialEq)]
struct Firma {
    dir: bool,
    dev: u64,
    ino: u64,
    len: u64,
    sec: i64,
    ns: i64,
}
fn firma(p: &Path) -> Result<Firma> {
    let m = p.symlink_metadata()?;
    ensure!(m.is_file() || m.is_dir(), "Tipo no compatible");
    Ok(Firma {
        dir: m.is_dir(),
        dev: m.dev(),
        ino: m.ino(),
        len: m.len(),
        sec: m.mtime(),
        ns: m.mtime_nsec(),
    })
}
pub struct Inventario(Vec<(PathBuf, Firma)>);
impl Inventario {
    pub fn leer(p: &Path) -> Result<Self> {
        let mut items = Vec::new();
        walk(p, &mut |a| {
            items.push((a.to_owned(), firma(a)?));
            Ok(())
        })?;
        Ok(Self(items))
    }
    pub fn verificar(&self) -> Result<()> {
        for (path, old) in &self.0 {
            check()?;
            ensure!(firma(path)? == *old, "El origen cambió durante la copia");
        }
        Ok(())
    }
    pub fn retirar(self) -> Result<()> {
        for (path, old) in self.0.into_iter().rev() {
            let now = firma(&path)?;
            if old.dir {
                ensure!(
                    old.ino == now.ino && old.dev == now.dev,
                    "Carpeta modificada"
                );
                fs::remove_dir(path)?;
            } else {
                ensure!(old == now, "Archivo modificado. Se conserva la copia");
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}
pub fn borrar(p: &Path) -> Result<()> {
    check()?;
    let m = p.symlink_metadata()?;
    if m.is_dir() {
        for e in p.read_dir()? {
            borrar(&e?.path())?
        }
        fs::remove_dir(p)?;
    } else {
        fs::remove_file(p)?;
        DONE.fetch_add(m.len(), Relaxed);
    }
    Ok(())
}
