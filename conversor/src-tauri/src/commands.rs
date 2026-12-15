use std::path::PathBuf;
use tauri::command;

#[command]
pub fn pick_files() -> Result<Vec<String>, String> {
    let files = rfd::FileDialog::new()
        .set_title("Seleccionar archivos")
        .pick_files()
        .unwrap_or_default();
    Ok(files
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect())
}

#[command]
pub fn pick_output_folder() -> Result<Option<String>, String> {
    Ok(rfd::FileDialog::new()
        .set_title("Seleccionar carpeta de destino")
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned()))
}

#[command]
pub fn open_output_folder(path: String) -> Result<(), String> {
    let folder = PathBuf::from(path);
    if !folder.is_dir() {
        return Err("La carpeta de destino no existe.".into());
    }

    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(folder).spawn();
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("xdg-open").arg(folder).spawn();

    result
        .map(|_| ())
        .map_err(|error| format!("No se pudo abrir la carpeta: {error}"))
}

