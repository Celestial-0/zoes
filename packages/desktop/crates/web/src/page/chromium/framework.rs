use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

/// Chromium finds the GPU, renderer and other helpers beside this one by appending to its name.
const HELPER: &str = "Zoes Helper";

/// Call before any CEF function.
pub(super) fn load() -> Result<(), String> {
    static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
    LOADED.get_or_init(open).clone()
}

fn open() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let helper = std::env::args().any(|a| a.starts_with("--type="));
    let binary = binary(&exe, helper).ok_or_else(|| format!("no {FRAMEWORK} in the app"))?;
    let name = std::ffi::CString::new(binary.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: a valid C string. The framework stays loaded for the life of the process.
    if unsafe { cef::load_library(Some(&*name.as_ptr().cast())) } != 1 {
        return Err(format!("couldn't load {}", binary.display()));
    }
    Ok(())
}

fn binary(exe: &Path, helper: bool) -> Option<PathBuf> {
    let up = if helper { "../../.." } else { "../Frameworks" };
    let binary = exe.parent()?.join(up).join(FRAMEWORK).join("Chromium Embedded Framework");
    binary.exists().then_some(binary)
}

/// The framework, the app bundle, and the helper.
pub(super) fn bundle(exe: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let contents = exe.parent()?.parent()?;
    let frameworks = contents.join("Frameworks");
    let helper = frameworks.join(format!("{HELPER}.app/Contents/MacOS/{HELPER}"));
    (frameworks.join(FRAMEWORK).exists() && helper.exists())
        .then(|| (frameworks.join(FRAMEWORK), contents.parent().map(Path::to_path_buf).unwrap_or_default(), helper))
}
