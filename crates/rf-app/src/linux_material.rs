//! GNOME Shell owns the pixels behind a Wayland surface. Only exchange a
//! process id and blur radius with the extension, never capture the screen.
#[derive(Default)]
pub(crate) struct Cache {
    pub radius: u32,
    pub active: bool,
    pub generation: u64,
    pub applied: bool,
}

pub(crate) fn apply(radius: u32) -> bool {
    let result = std::process::Command::new("gdbus")
        .args(["call", "--session", "--timeout", "2", "--dest", "org.gnome.Shell",
               "--object-path", "/org/rustyfiles/Glass", "--method", "org.rustyfiles.Glass.Apply"])
        .arg(std::process::id().to_string()).arg(radius.to_string()).output();
    let (active, message) = match result {
        Ok(out) if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "(true,)" =>
            (true, format!("Camada confirmada pelo GNOME, raio={radius}")),
        Ok(out) if !out.status.success() =>
            (false, format!("Erro D-Bus: {}", String::from_utf8_lossy(&out.stderr).trim())),
        Ok(_) if radius == 0 => (false, "Desfoque desligado".into()),
        Ok(_) => (false, "Sem camada. Consulta bash scripts/glass.sh status com a janela aberta.".into()),
        Err(e) => (false, format!("Falha ao executar gdbus: {e}")),
    };
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    if let Ok(mut last) = LAST.lock() {
        if *last != message {
            eprintln!("[Glass] {message}");
            *last = message;
        }
    }
    active
}
