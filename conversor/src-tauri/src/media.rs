use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tauri::{command, AppHandle, Emitter};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRequest {
    pub job_id: String,
    pub files: Vec<String>,
    pub output_dir: Option<String>,
    pub kind: MediaKind,
    pub format: String,
    #[serde(default)]
    pub remux: bool,
    #[serde(default)]
    pub extract_audio: bool,
    pub resolution: Option<String>,
    pub preset: Option<String>,
    pub crf: Option<u8>,
    pub bitrate: Option<String>,
    #[serde(default)]
    pub lossless: bool,
    #[serde(default)]
    pub normalize: bool,
    pub trim_start: Option<f64>,
    pub trim_end: Option<f64>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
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
pub async fn convert_media(
    app: AppHandle,
    request: MediaRequest,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || run_conversion(app, request))
        .await
        .map_err(|error| format!("Falló la tarea de conversión: {error}"))?
}

fn run_conversion(app: AppHandle, request: MediaRequest) -> Result<Vec<String>, String> {
    validate_media_request(&request)?;
    let total = request.files.len();
    let output_dir = match request.output_dir.as_deref() {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => PathBuf::from(&request.files[0])
            .parent()
            .ok_or("No se pudo determinar la carpeta de destino.")?
            .to_path_buf(),
    };
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("No se pudo crear la carpeta de destino: {error}"))?;

    let mut outputs = Vec::with_capacity(total);
    for (index, file) in request.files.iter().enumerate() {
        let input = validate_input(file)?;
        let output = output_path(&input, &output_dir, &request.format);
        let duration = probe_duration(&input).unwrap_or(0.0);
        emit_progress(
            &app,
            &request.job_id,
            index + 1,
            total,
            0,
            format!("Procesando {}", input.file_name().unwrap_or_default().to_string_lossy()),
        );

        match run_ffmpeg(&app, &request, &input, &output, index + 1, total, duration) {
            Ok(()) => outputs.push(output.to_string_lossy().into_owned()),
            Err(error) => {
                let _ = fs::remove_file(&output);
                return Err(error);
            }
        }
    }
    emit_progress(&app, &request.job_id, total, total, 100, "Conversión completada".into());
    Ok(outputs)
}

fn validate_media_request(request: &MediaRequest) -> Result<(), String> {
    if request.files.is_empty() {
        return Err("Añade al menos un archivo.".into());
    }
    let allowed: &[&str] = match request.kind {
        MediaKind::Video => &["mp4", "mkv", "webm", "mov", "avi", "gif", "mp3", "wav", "flac", "ogg", "aac", "m4a", "opus"],
        MediaKind::Audio => &["mp3", "wav", "flac", "ogg", "aac", "m4a", "opus"],
    };
    if !allowed.contains(&request.format.to_ascii_lowercase().as_str()) {
        return Err("El formato de salida seleccionado no es válido.".into());
    }
    if request.kind_matches_audio() && request.lossless && !matches!(request.format.as_str(), "wav" | "flac") {
        return Err("La salida sin pérdida requiere formato WAV o FLAC.".into());
    }
    if let Some(start) = request.trim_start {
        if !start.is_finite() || start < 0.0 {
            return Err("El inicio del recorte debe ser un tiempo válido y no negativo.".into());
        }
    }
    if let Some(end) = request.trim_end {
        if !end.is_finite() || end <= request.trim_start.unwrap_or(0.0) {
            return Err("El fin del recorte debe ser posterior al inicio.".into());
        }
    }
    if let Some(resolution) = &request.resolution {
        if !["1080", "720", "480"].contains(&resolution.as_str()) {
            return Err("La resolución seleccionada no es válida.".into());
        }
    }
    if let Some(preset) = &request.preset {
        if !["ultrafast", "fast"].contains(&preset.as_str()) {
            return Err("El preset seleccionado no es válido.".into());
        }
    }
    if request.crf.is_some_and(|value| value > 51) {
        return Err("CRF debe estar entre 0 y 51.".into());
    }
    if request.bitrate.as_deref().is_some_and(|value| !["128k", "192k", "320k"].contains(&value)) {
        return Err("El bitrate seleccionado no es válido.".into());
    }
    Ok(())
}

impl MediaRequest {
    fn kind_matches_audio(&self) -> bool {
        matches!(self.kind, MediaKind::Audio)
    }
}

fn run_ffmpeg(
    app: &AppHandle,
    request: &MediaRequest,
    input: &Path,
    output: &Path,
    current: usize,
    total: usize,
    duration: f64,
) -> Result<(), String> {
    let ffmpeg = find_program(&["ffmpeg"]).ok_or("No se encontró FFmpeg. Instálalo o añádelo al PATH.")?;
    let audio_only = request.kind_matches_audio()
        || request.extract_audio
        || ["mp3", "wav", "flac", "ogg", "aac", "m4a", "opus"].contains(&request.format.as_str());
    let try_remux = request.remux && !audio_only && request.resolution.is_none();
    let first_error = execute_ffmpeg(
        &ffmpeg,
        &ffmpeg_args(request, input, output, audio_only, try_remux),
        app,
        request,
        current,
        total,
        duration,
    )?;
    if let Some(error) = first_error {
        if !try_remux {
            return Err(format!("FFmpeg no pudo convertir {}: {}", input.display(), error.trim()));
        }
        let _ = fs::remove_file(output);
        let fallback_error = execute_ffmpeg(
            &ffmpeg,
            &ffmpeg_args(request, input, output, audio_only, false),
            app,
            request,
            current,
            total,
            duration,
        )?;
        if let Some(fallback_error) = fallback_error {
            return Err(format!(
                "FFmpeg no pudo convertir {} ni remuxearlo ni transcodificarlo: {}",
                input.display(),
                fallback_error.trim()
            ));
        }
    }
    Ok(())
}

fn ffmpeg_args(
    request: &MediaRequest,
    input: &Path,
    output: &Path,
    audio_only: bool,
    remux: bool,
) -> Vec<String> {
    let mut args = vec!["-hide_banner".to_string(), "-y".into()];
    if let Some(start) = request.trim_start.filter(|_| audio_only) {
        args.extend(["-ss".into(), start.to_string()]);
    }
    args.extend(["-i".into(), input.to_string_lossy().into_owned()]);
    if audio_only {
        args.push("-vn".into());
        if let Some(end) = request.trim_end {
            let start = request.trim_start.unwrap_or(0.0);
            args.extend(["-t".into(), (end - start).to_string()]);
        }
        if request.normalize {
            args.extend(["-af".into(), "loudnorm".into()]);
        }
        if request.lossless {
            args.extend(["-c:a".into(), if request.format == "wav" { "pcm_s16le" } else { "flac" }.into()]);
        } else if let Some(bitrate) = &request.bitrate {
            args.extend(["-b:a".into(), bitrate.clone()]);
        }
    } else if remux {
        args.extend(["-c".into(), "copy".into()]);
    } else {
        match request.format.as_str() {
            "gif" => {
                let filter = request
                    .resolution
                    .as_deref()
                    .map(|height| format!("fps=12,scale=-2:{height}:flags=lanczos"))
                    .unwrap_or_else(|| "fps=12,scale=640:-1:flags=lanczos".into());
                args.extend(["-an".into(), "-vf".into(), filter, "-loop".into(), "0".into()]);
            }
            "webm" => {
                args.extend([
                    "-c:v".into(), "libvpx-vp9".into(),
                    "-deadline".into(), "realtime".into(),
                    "-cpu-used".into(), "4".into(),
                    "-crf".into(), request.crf.unwrap_or(32).to_string(),
                    "-b:v".into(), "0".into(),
                ]);
                if let Some(height) = &request.resolution {
                    args.extend(["-vf".into(), format!("scale=-2:{height}")]);
                }
            }
            "avi" => {
                args.extend(["-c:v".into(), "mpeg4".into(), "-q:v".into(), "4".into()]);
                if let Some(height) = &request.resolution {
                    args.extend(["-vf".into(), format!("scale=-2:{height}")]);
                }
            }
            _ => {
                args.extend([
                    "-c:v".into(), "libx264".into(),
                    "-preset".into(), request.preset.as_deref().unwrap_or("fast").into(),
                    "-crf".into(), request.crf.unwrap_or(23).to_string(),
                ]);
                if let Some(height) = &request.resolution {
                    args.extend(["-vf".into(), format!("scale=-2:{height}")]);
                }
            }
        }
    }
    args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into()]);
    args.push(output.to_string_lossy().into_owned());
    args
}

fn execute_ffmpeg(
    ffmpeg: &str,
    args: &[String],
    app: &AppHandle,
    request: &MediaRequest,
    current: usize,
    total: usize,
    duration: f64,
) -> Result<Option<String>, String> {
    let mut child = Command::new(ffmpeg)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("No se pudo iniciar FFmpeg: {error}"))?;
    let stderr = child.stderr.take().ok_or("No se pudo leer la salida de FFmpeg.")?;
    let stderr_reader = std::thread::spawn(move || {
        BufReader::new(stderr).lines().flatten().collect::<Vec<_>>().join("\n")
    });

    let stdout = child.stdout.take().ok_or("No se pudo leer el progreso de FFmpeg.")?;
    for line in BufReader::new(stdout).lines().flatten() {
        if let Some(value) = line.strip_prefix("out_time_ms=") {
            if let Ok(microseconds) = value.parse::<f64>() {
                let percent = if duration > 0.0 {
                    ((microseconds / 1_000_000.0 / duration) * 100.0).clamp(0.0, 99.0) as u8
                } else {
                    0
                };
                emit_progress(
                    app,
                    &request.job_id,
                    current,
                    total,
                    percent,
                    format!("Procesando archivo {current} de {total}"),
                );
            }
        }
    }
    let status = child.wait().map_err(|error| format!("No se pudo esperar a FFmpeg: {error}"))?;
    let stderr_text = stderr_reader.join().unwrap_or_default();
    Ok((!status.success()).then_some(stderr_text))
}

fn probe_duration(input: &Path) -> Option<f64> {
    let ffprobe = find_program(&["ffprobe"])?;
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(input)
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

fn validate_input(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path)
        .canonicalize()
        .map_err(|error| format!("No se pudo acceder al archivo: {error}"))?;
    if !path.is_file() {
        return Err(format!("No es un archivo: {}", path.display()));
    }
    Ok(path)
}

fn output_path(input: &Path, output_dir: &Path, extension: &str) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let base = format!("{stem}_converted");
    let mut output = output_dir.join(format!("{base}.{extension}"));
    let mut suffix = 2;
    while output.exists() {
        output = output_dir.join(format!("{base}_{suffix}.{extension}"));
        suffix += 1;
    }
    output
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

fn emit_progress(app: &AppHandle, job_id: &str, current: usize, total: usize, percent: u8, message: String) {
    let _ = app.emit(
        "task-progress",
        ProgressUpdate { job_id: job_id.into(), current, total, percent, message },
    );
}
