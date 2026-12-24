//! F3D (f3d.app), a free viewer of 3D models, when the user has it installed: it shows a model in DirectLook (`look/viewers/model.rs`).
//!
//! WHY A PROGRAM OF ITS OWN. It reads some thirty formats, STEP and FBX among them, with their materials. A damaged model can end only
//! that process, never the file manager. Nothing of it comes with us: without it installed the models keep the previews they had.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The types that are models and nothing else (F3D reads some pictures and medical scans too).
pub const EXTENSIONS: &[&str] = &[
    "glb", "gltf", "fbx", "obj", "stl", "ply", "step", "stp", "iges", "igs", "brep", "dae", "3ds", "3mf", "off", "usd", "usda", "usdc", "usdz", "abc", "wrl",
    "vrml", "drc", "splat", "spz",
];

/// Whether a file with this extension (lower case) is a model F3D opens.
pub fn is_model(ext: &str) -> bool {
    EXTENSIONS.contains(&ext)
}

/// The folder F3D's programs are in. The first call looks for it on the disk, so it belongs on a worker (`look_for`).
fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            let usual = std::env::var_os("ProgramFiles").map(|d| PathBuf::from(d).join(r"F3D\bin"));
            usual
                .filter(|d| d.join("f3d.exe").is_file())
                .or_else(|| rf_win::editors::registered_program("F3D", r"bin\f3d.exe").and_then(|exe| exe.parent().map(Path::to_path_buf)))
        })
        .as_deref()
}

pub fn installed() -> bool {
    folder().is_some()
}

/// The program that opens a window.
pub fn viewer() -> Option<PathBuf> {
    folder().map(|d| d.join("f3d.exe"))
}

#[cfg(test)]
mod tests {
    use super::is_model;

    #[test]
    fn models_are_told_from_what_f3d_also_reads() {
        assert!(is_model("glb") && is_model("step"));
        assert!(!is_model("png") && !is_model("dcm"), "a picture and a scan keep their own viewers");
    }
}
