use super::*;
fn raiz_pruebas() -> Result<std::path::PathBuf> {
    if let Some(value) = std::env::var_os("CARPETAS_PRUEBAS") {
        let path = std::path::PathBuf::from(value);
        anyhow::ensure!(path.is_absolute(), "CARPETAS_PRUEBAS debe ser absoluta");
        return Ok(path);
    }
    Ok(std::env::current_dir()?)
}
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
macro_rules! caso {
 ($test:ident,$root:ident,$f:ident,$name:ident,$body:block)=>{
 #[test] fn $test()->Result<()>{
 let _lock=LOCK.lock().unwrap();
    let $root = raiz_pruebas()?.join(format!("tmp/test-{}", std::process::id()));
    fs::create_dir_all(&$root)?;
    let _guard = Stage($root.clone());
    let $f = |o: &str, a: &str, b: &str, c: &str| {
        run(vec![
            o.into(),
            $root.join(a).display().to_string(),
            if o.starts_with("search") {
                b.into()
            } else {
                $root.join(b).display().to_string()
            },
            c.into(),
        ])
    };
let $name="café🌞.txt";
$body
Ok(())
}
}
}
caso!(inventario, root, _f, _name, {
    let tree = root.join("origen");
    fs::create_dir(&tree)?;
    fs::write(tree.join("a"), "1")?;
    let inventory = traslado::Inventario::leer(&tree)?;
    copy(&tree, &root.join("copia"))?;
    fs::write(tree.join("a"), "cambio")?;
    assert!(inventory.verificar().is_err());
    let inventory = traslado::Inventario::leer(&tree)?;
    copy(&tree, &root.join("copia2"))?;
    inventory.verificar()?;
    inventory.retirar()?;
    assert!(!tree.exists());
    assert_eq!(fs::read(root.join("copia2/a"))?, b"cambio");
});
caso!(conflictos_y_movimientos, root, f, name, {
    fs::write(root.join(name), "uno")?;
    f("mkdir", "", "carpeta", "")?;
    f("copy", name, "dos", "")?;
    fs::write(root.join("dos"), "otro")?;
    assert_eq!(f("move", name, "dos", "")?, "conflict");
    f("copy", name, "dos", "both")?;
    assert_eq!(fs::read(root.join("dos"))?, b"otro");
    f("copy", name, "dos", "replace")?;
    assert_eq!(fs::read(root.join("dos"))?, b"uno");
    f("move", "dos", "papelera", "")?;
    f("move", "papelera", "dos", "")?;
    assert!(f("move", "carpeta", "carpeta/sub", "").is_err());
    assert!(f("copy", name, name, "replace").is_err());
});
caso!(comprimir, root, f, name, {
    fs::write(root.join(name), "uno")?;
    for ext in ["zip", "7z"] {
        let n = format!("a.{ext}");
        f(ext, name, &n, "")?;
        assert!(f("list", &n, "", "")?.to_string().contains(name));
        f("extract", &n, ext, "")?;
        assert_eq!(fs::read(root.join(ext).join(name))?, b"uno");
    }
});
caso!(rar, root, _f, _name, {
    // Use the multi-volume RAR fixture from the repository's shared rf-archive crate.
    let rar = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/rf-archive/tests/data/volumes/vol.part1.rar");
    assert_eq!(archivo::list(&rar)?.as_array().unwrap().len(), 3);
    archivo::make("extract", &rar, &root.join("rar"))?;
});
caso!(zip_malicioso, root, f, _name, {
    let mut z = zip::ZipWriter::new(File::create(root.join("bad.zip"))?);
    z.start_file("../fuga", zip::write::SimpleFileOptions::default())?;
    z.write_all(b"error")?;
    z.finish()?;
    assert!(f("extract", "bad.zip", "out", "").is_err());
    assert!(!root.join("fuga").exists());
});
caso!(enlaces, root, f, name, {
    fs::write(root.join(name), "uno")?;
    f("mkdir", "", "carpeta", "")?;
    std::os::unix::fs::symlink(root.join(name), root.join("carpeta/enlace"))?;
    assert!(f("copy", "carpeta", "otra", "").is_err());
    f("delete", "carpeta", "", "")?;
    assert!(root.join(name).exists());
});
caso!(cancelar, root, f, _name, {
    fs::write(root.join("big"), vec![1; 8 << 20])?;
    DONE.store(0, Relaxed);
    let t = std::thread::spawn(|| {
        while DONE.load(Relaxed) == 0 {
            std::thread::yield_now()
        }
        STOP.store(true, Relaxed)
    });
    assert!(f("copy", "big", "partial", "").is_err());
    t.join().unwrap();
    STOP.store(false, Relaxed);
    assert!(!root.join("partial").exists());
    assert_eq!(f("size", "big", "", "")?, 8 << 20);
});
caso!(busqueda_masiva, root, f, _name, {
    f("mkdir", "", "muchos", "")?;
    for i in 0..10000 {
        File::create(root.join(format!("muchos/Árbol{i}")))?;
    }
    assert_eq!(
        f("search", "muchos", "árbol", "")?
            .as_array()
            .unwrap()
            .len(),
        10000
    );
});
caso!(fechas, root, f, _name, {
    let d = root.join("d");
    fs::create_dir(&d)?;
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1600000000);
    File::create(d.join("x"))?.set_modified(time)?;
    File::open(&d)?.set_modified(time)?;
    f("copy", "d", "e", "")?;
    for a in ["e", "e/x"] {
        assert_eq!(root.join(a).metadata()?.modified()?, time)
    }
});
caso!(reemplazo_y_recuperacion, root, _f, _name, {
    let a = root.join("a");
    let b = root.join("b");
    for no_flags in [false, true] {
        fs::write(&a, "nuevo")?;
        fs::write(&b, "viejo")?;
        let r = move |x: &Path, y: &Path, k| {
            if k == 2 || no_flags {
                Err(std::io::Error::from_raw_os_error(libc::EINVAL))
            } else {
                rename(x, y, k)
            }
        };
        assert!(publish_with(&a, &b, false, &r).is_err());
        assert!(
            publish_with(
                &a,
                &b,
                true,
                &move |x, y, k| if k == 1 && x.ends_with("a") {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                } else {
                    r(x, y, k)
                }
            )
            .is_err()
        );
        assert_eq!(fs::read(&b)?, b"viejo");
        publish_with(&a, &b, true, &r)?;
        assert_eq!(fs::read(&b)?, b"nuevo");
    }
});
caso!(ocultar_papelera, root, f, _name, {
    fs::create_dir(root.join(".Carpetas-Papelera"))?;
    assert_eq!(f("searchAll", "", "", "")?, json!([]));
});
caso!(traslado_exdev,root,f,_name,{
 fs::write(root.join("simular-exdev"),"hola")?;
 f("move","simular-exdev","otro","")?;
 assert_eq!(fs::read(root.join("otro"))?,b"hola");
 assert!(!root.join("simular-exdev").exists());
});
caso!(parcial_y_escape,root,f,_name,{
 for evil in [false,true]{
 let mut z=zip::ZipWriter::new(File::create(root.join("p.zip"))?);
 for n in ["d/a","b",if evil {"../fuga"}else{"c"}]{
 z.start_file(n,zip::write::SimpleFileOptions::default())?;
 z.write_all(b"texto")?;
 }
 z.finish()?;
 let r=f(r#"partial:["d/a"]"#,"p.zip",if evil {"mal"}else{"bien"},"");
 assert_eq!(r.is_err(),evil);
 }
 assert!(!root.join("mal").exists() && !root.join("bien/b").exists());
 assert_eq!(fs::read(root.join("bien/d/a"))?,b"texto");
 assert!(f(r#"partial:["../fuga"]"#,"p.zip","otro","").is_err());
});
