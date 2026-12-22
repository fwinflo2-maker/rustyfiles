use super::*;
use rf_archive::{self as ar, Format};
fn entries(p: &Path) -> Result<Vec<ar::ArchiveEntry>> {
    let items = ar::list(p)?;
    for item in &items {
        check()?;
        let name = item.path.replace('\\', "/");
        ensure!(
            !name.starts_with('/') && !name.contains(':') && !name.split('/').any(|s| s == ".."),
            "Ruta peligrosa en el comprimido"
        )
    }
    Ok(items)
}
pub fn list(p: &Path) -> Result<Value> {
    Ok(json!(
        entries(p)?
            .into_iter()
            .map(|e| format!("{}{}", e.path, if e.is_dir { "/" } else { "" }))
            .collect::<Vec<_>>()
    ))
}
pub fn make(op: &str, p: &Path, q: &Path) -> Result<()> {
    let mut progress = |v: ar::Progress| DONE.store(v.done_bytes, Relaxed);
    let cancel = || STOP.load(Relaxed);
    match op {
        "extract" => {
            entries(p)?;
            fs::create_dir(q)?;
            ar::extract(p, q, &mut progress, &cancel)?;
            walk(q, &mut |_| Ok(()))?;
        }
        "zip" | "7z" => {
            walk(p, &mut |_| Ok(()))?;
            ar::compress(
                &[p.to_owned()],
                q,
                if op == "zip" {
                    Format::Zip
                } else {
                    Format::SevenZ
                },
                3,
                &mut progress,
                &cancel,
            )?;
        }
        _ => bail!("Formato desconocido"),
    }
    Ok(())
}

pub fn partial(p: &Path, q: &Path, selection: &str) -> Result<()> {
    let paths: Vec<String> = serde_json::from_str(selection)?;
    ensure!(!paths.is_empty(), "Selecciona elementos");
    let tmp = q.with_file_name("contenido");
    for name in &paths {
        check()?;
        ensure!(
            name.split('/')
                .all(|n| !matches!(n, "" | "." | "..") && !n.contains(['\\', ':'])),
            "Ruta inválida"
        );
    }
    entries(p)?;
    fs::create_dir(&tmp)?;
    let options = ar::Options {
        only: paths.clone(),
        ..Default::default()
    };
    ar::extract_with(
        p,
        &tmp,
        &options,
        &mut |v| DONE.store(v.done_bytes, Relaxed),
        &|| STOP.load(Relaxed),
    )?;
    walk(&tmp, &mut |_| Ok(()))?;
    // rf-archive's path filter is case-insensitive, so publish only the exact requested paths.
    fs::create_dir(q)?;
    for name in paths {
        check()?;
        let target = q.join(&name);
        fs::create_dir_all(target.parent().unwrap())?;
        publish(&tmp.join(name), &target, false)?;
    }
    Ok(())
}
