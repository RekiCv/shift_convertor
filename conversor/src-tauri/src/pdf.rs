use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{command, AppHandle, Emitter};
use tempfile::NamedTempFile;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfRequest {
    pub job_id: String,
    pub action: PdfAction,
    pub files: Vec<String>,
    pub output_dir: Option<String>,
    pub password: Option<String>,
    pub confirm_password: Option<String>,
    pub page_range: Option<String>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum PdfAction {
    Encrypt,
    Decrypt,
    Merge,
    Split,
    Compress,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressUpdate {
    job_id: String,
    current: usize,
    total: usize,
    percent: u8,
    message: String,
}

#[command]
pub async fn process_pdf(app: AppHandle, request: PdfRequest) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || run_pdf(app, request))
        .await
        .map_err(|error| format!("Falló la tarea PDF: {error}"))?
}

fn run_pdf(app: AppHandle, request: PdfRequest) -> Result<Vec<String>, String> {
    validate_request(&request)?;
    let files = request
        .files
        .iter()
        .map(|file| validate_pdf(file))
        .collect::<Result<Vec<_>, _>>()?;
    let output_dir = match request.output_dir.as_deref() {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => files[0].parent().unwrap_or(Path::new(".")).to_path_buf(),
    };
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("No se pudo crear la carpeta de destino: {error}"))?;

    let total = if matches!(request.action, PdfAction::Split) {
        if request.page_range.as_deref() == Some("all") {
            page_count(&files[0])?
        } else {
            1
        }
    } else {
        1
    };
    emit(&app, &request.job_id, 0, total, "Preparando operación PDF".into());
    let result = match request.action {
        PdfAction::Encrypt => encrypt(&files[0], &output_dir, request.password.as_deref().unwrap_or(""))?,
        PdfAction::Decrypt => decrypt(&files[0], &output_dir, request.password.as_deref().unwrap_or(""))?,
        PdfAction::Merge => merge(&files, &output_dir)?,
        PdfAction::Split => split(
            &files[0],
            &output_dir,
            request.page_range.as_deref().unwrap_or(""),
            &app,
            &request.job_id,
        )?,
        PdfAction::Compress => compress(&files[0], &output_dir)?,
    };
    let outputs = match result {
        PdfResult::One(path) => vec![path],
        PdfResult::Many(paths) => paths,
    };
    emit(&app, &request.job_id, total, total, "Operación PDF completada".into());
    Ok(outputs)
}

enum PdfResult {
    One(String),
    Many(Vec<String>),
}

fn validate_request(request: &PdfRequest) -> Result<(), String> {
    if request.files.is_empty() {
        return Err("Añade al menos un PDF.".into());
    }
    match request.action {
        PdfAction::Merge if request.files.len() < 2 => {
            return Err("Selecciona al menos dos archivos para unir.".into())
        }
        PdfAction::Encrypt => {
            let password = request.password.as_deref().unwrap_or("");
            if password.len() < 8 {
                return Err("La contraseña nueva debe tener al menos 8 caracteres.".into());
            }
            if password.contains('\n') || password.contains('\r') {
                return Err("La contraseña no puede contener saltos de línea.".into());
            }
            if request.confirm_password.as_deref() != Some(password) {
                return Err("Las contraseñas no coinciden.".into());
            }
        }
        PdfAction::Decrypt if request.password.as_deref().unwrap_or("").is_empty() => {
            return Err("Introduce la contraseña actual del PDF.".into())
        }
        PdfAction::Decrypt
            if request
                .password
                .as_deref()
                .is_some_and(|password| password.contains('\n') || password.contains('\r')) =>
        {
            return Err("La contraseña no puede contener saltos de línea.".into())
        }
        PdfAction::Split => {
            let range = request.page_range.as_deref().unwrap_or("");
            if range != "all" && !valid_range_syntax(range) {
                return Err("Indica un rango válido, por ejemplo 1-3 o 2,4-6.".into());
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_pdf(file: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(file)
        .canonicalize()
        .map_err(|error| format!("No se pudo acceder al archivo: {error}"))?;
    if !path.is_file() || path.extension().and_then(|ext| ext.to_str()).map_or(true, |ext| !ext.eq_ignore_ascii_case("pdf")) {
        return Err(format!("El archivo no es un PDF válido: {}", path.display()));
    }
    Ok(path)
}

fn encrypt(input: &Path, output_dir: &Path, password: &str) -> Result<PdfResult, String> {
    let output = unique_path(output_dir, input, "_encrypted");
    let mut args_file = NamedTempFile::new()
        .map_err(|error| format!("No se pudo crear el archivo temporal de credenciales: {error}"))?;
    write!(
        args_file,
        "--encrypt\n--user-password={password}\n--owner-password={password}\n--bits=256\n"
    )
        .map_err(|error| format!("No se pudo guardar la credencial temporal: {error}"))?;
    let status = Command::new(qpdf()?)
        .arg(format!("@{}", args_file.path().display()))
        .arg("--")
        .arg(input)
        .arg(&output)
        .output()
        .map_err(|error| format!("No se pudo iniciar qpdf: {error}"))?;
    check_command(status.status.success(), &status.stderr, "No se pudo cifrar el PDF")?;
    Ok(PdfResult::One(output.to_string_lossy().into_owned()))
}

fn decrypt(input: &Path, output_dir: &Path, password: &str) -> Result<PdfResult, String> {
    let output = unique_path(output_dir, input, "_decrypted");
    let mut password_file = NamedTempFile::new()
        .map_err(|error| format!("No se pudo crear el archivo temporal de credenciales: {error}"))?;
    password_file
        .write_all(password.as_bytes())
        .map_err(|error| format!("No se pudo guardar la credencial temporal: {error}"))?;
    let status = Command::new(qpdf()?)
        .arg(format!("--password-file={}", password_file.path().display()))
        .arg("--decrypt")
        .arg(input)
        .arg(&output)
        .output()
        .map_err(|error| format!("No se pudo iniciar qpdf: {error}"))?;
    check_command(status.status.success(), &status.stderr, "No se pudo descifrar el PDF")?;
    Ok(PdfResult::One(output.to_string_lossy().into_owned()))
}

fn merge(inputs: &[PathBuf], output_dir: &Path) -> Result<PdfResult, String> {
    let output = output_dir.join("merged.pdf");
    let output = avoid_collision(output);
    let mut command = Command::new(qpdf()?);
    command.arg("--empty").arg("--pages");
    for input in inputs {
        command.arg(input).arg("1-z");
    }
    let status = command
        .arg("--")
        .arg(&output)
        .output()
        .map_err(|error| format!("No se pudo iniciar qpdf: {error}"))?;
    check_command(status.status.success(), &status.stderr, "No se pudieron unir los PDF")?;
    Ok(PdfResult::One(output.to_string_lossy().into_owned()))
}

fn split(input: &Path, output_dir: &Path, range: &str, app: &AppHandle, job_id: &str) -> Result<PdfResult, String> {
    let count = page_count(input)?;
    let ranges = if range == "all" {
        (1..=count).map(|page| page.to_string()).collect::<Vec<_>>()
    } else {
        validate_range(range, count)?
    };
    let mut outputs = Vec::with_capacity(ranges.len());
    for (index, pages) in ranges.iter().enumerate() {
        let output = output_dir.join(format!("page_{pages}.pdf"));
        let output = avoid_collision(output);
        let status = Command::new(qpdf()?)
            .arg(input)
            .arg("--pages")
            .arg(".")
            .arg(pages)
            .arg("--")
            .arg(&output)
            .output()
            .map_err(|error| format!("No se pudo iniciar qpdf: {error}"))?;
        check_command(status.status.success(), &status.stderr, "No se pudo dividir el PDF")?;
        outputs.push(output.to_string_lossy().into_owned());
        emit(app, job_id, index + 1, ranges.len(), format!("Extrayendo página/rango {pages}"));
    }
    Ok(PdfResult::Many(outputs))
}

fn compress(input: &Path, output_dir: &Path) -> Result<PdfResult, String> {
    let gs = find_program(&["gs", "gswin64c", "gswin32c"])
        .ok_or("No se encontró Ghostscript. Instálalo para comprimir PDFs localmente.")?;
    let output = unique_path(output_dir, input, "_compressed");
    let status = Command::new(gs)
        .args([
            "-sDEVICE=pdfwrite",
            "-dCompatibilityLevel=1.5",
            "-dPDFSETTINGS=/ebook",
            "-dNOPAUSE",
            "-dBATCH",
            "-dQUIET",
        ])
        .arg(format!("-sOutputFile={}", output.display()))
        .arg(input)
        .output()
        .map_err(|error| format!("No se pudo iniciar Ghostscript: {error}"))?;
    check_command(status.status.success(), &status.stderr, "No se pudo comprimir el PDF")?;
    Ok(PdfResult::One(output.to_string_lossy().into_owned()))
}

fn page_count(input: &Path) -> Result<usize, String> {
    let output = Command::new(qpdf()?)
        .arg("--show-npages")
        .arg(input)
        .output()
        .map_err(|error| format!("No se pudo iniciar qpdf: {error}"))?;
    if !output.status.success() {
        return Err(format!("No se pudo leer el PDF: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| "qpdf devolvió un número de páginas no válido.".into())
}

fn validate_range(range: &str, page_count: usize) -> Result<Vec<String>, String> {
    let mut pages = Vec::new();
    for part in range.split(',').map(str::trim) {
        if let Some((start, end)) = part.split_once('-') {
            let start: usize = start.trim().parse().map_err(|_| "Rango de páginas no válido.")?;
            let end: usize = end.trim().parse().map_err(|_| "Rango de páginas no válido.")?;
            if start == 0 || end < start || end > page_count {
                return Err(format!("El rango debe estar entre 1 y {page_count}."));
            }
            pages.push(format!("{start}-{end}"));
        } else {
            let page: usize = part.parse().map_err(|_| "Número de página no válido.")?;
            if page == 0 || page > page_count {
                return Err(format!("Las páginas deben estar entre 1 y {page_count}."));
            }
            pages.push(page.to_string());
        }
    }
    if pages.is_empty() {
        return Err("Indica al menos una página.".into());
    }
    Ok(pages)
}

fn valid_range_syntax(range: &str) -> bool {
    !range.is_empty()
        && range.split(',').all(|part| {
            let part = part.trim();
            if let Some((start, end)) = part.split_once('-') {
                start.trim().parse::<usize>().is_ok() && end.trim().parse::<usize>().is_ok()
            } else {
                part.parse::<usize>().is_ok()
            }
        })
}

fn unique_path(output_dir: &Path, input: &Path, suffix: &str) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    avoid_collision(output_dir.join(format!("{stem}{suffix}.pdf")))
}

fn avoid_collision(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let parent = path.parent().unwrap_or(Path::new("."));
    for index in 2.. {
        let candidate = parent.join(format!("{stem}_{index}.pdf"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn qpdf() -> Result<String, String> {
    find_program(&["qpdf"])
        .ok_or_else(|| "No se encontró qpdf. Instálalo para las operaciones PDF.".into())
}

fn find_program(names: &[&str]) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        for name in names {
            let candidate = directory.join(name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
            #[cfg(target_os = "windows")]
            {
                let candidate = directory.join(format!("{name}.exe"));
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

fn check_command(success: bool, stderr: &[u8], message: &str) -> Result<(), String> {
    if success {
        Ok(())
    } else {
        Err(format!("{message}: {}", String::from_utf8_lossy(stderr).trim()))
    }
}

fn emit(app: &AppHandle, job_id: &str, current: usize, total: usize, message: String) {
    let _ = app.emit(
        "task-progress",
        ProgressUpdate {
            job_id: job_id.into(),
            current,
            total,
            percent: if total == 0 { 0 } else { ((current * 100) / total).min(100) as u8 },
            message,
        },
    );
}
