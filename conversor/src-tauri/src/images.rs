use image::{
    codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder,
    ImageFormat as EncodingFormat, ImageReader, imageops::FilterType,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{command, AppHandle, Emitter};

const MAX_IMAGE_DIMENSION: u32 = 20_000;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRequest {
    pub job_id: String,
    pub files: Vec<String>,
    pub output_dir: Option<String>,
    pub format: OutputFormat,
    pub quality: u8,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Png,
    Jpg,
    Webp,
    Bmp,
    Tiff,
    Gif,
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
pub async fn convert_images(
    app: AppHandle,
    request: ImageRequest,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || run_conversion(app, request))
        .await
        .map_err(|error| format!("Falló la tarea de imágenes: {error}"))?
}

fn run_conversion(app: AppHandle, request: ImageRequest) -> Result<Vec<String>, String> {
    validate_request(&request)?;
    let inputs = request
        .files
        .iter()
        .map(|file| validate_input(file))
        .collect::<Result<Vec<_>, _>>()?;
    let output_dir = match request.output_dir.as_deref() {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => inputs[0]
            .parent()
            .ok_or("No se pudo determinar la carpeta de destino.")?
            .to_path_buf(),
    };
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("No se pudo crear la carpeta de destino: {error}"))?;

    let total = inputs.len();
    let mut outputs = Vec::with_capacity(total);
    for (index, input) in inputs.iter().enumerate() {
        let output = output_path(input, &output_dir, &request.format);
        emit_progress(
            &app,
            &request.job_id,
            index + 1,
            total,
            ((index * 100) / total) as u8,
            format!("Transformando imagen {} de {total}", index + 1),
        );
        match transform_image(input, &output, &request) {
            Ok(()) => outputs.push(output.to_string_lossy().into_owned()),
            Err(error) => {
                let _ = fs::remove_file(&output);
                return Err(error);
            }
        }
    }
    emit_progress(
        &app,
        &request.job_id,
        total,
        total,
        100,
        "Transformación de imágenes completada".into(),
    );
    Ok(outputs)
}

fn validate_request(request: &ImageRequest) -> Result<(), String> {
    if request.files.is_empty() {
        return Err("Añade al menos una imagen.".into());
    }
    if !(1..=100).contains(&request.quality) {
        return Err("La calidad debe estar entre 1 y 100.".into());
    }
    if let (Some(width), Some(height)) = (request.width, request.height) {
        validate_dimensions(width, height)?;
    }
    if request.width == Some(0) || request.height == Some(0) {
        return Err("El ancho y el alto deben ser mayores que cero.".into());
    }
    Ok(())
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err(format!("Las dimensiones deben estar entre 1 y {MAX_IMAGE_DIMENSION} píxeles."));
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("La imagen solicitada supera el límite de 100 megapíxeles.".into());
    }
    Ok(())
}

fn validate_input(file: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(file)
        .canonicalize()
        .map_err(|error| format!("No se pudo acceder al archivo: {error}"))?;
    if !path.is_file() {
        return Err(format!("No es un archivo: {}", path.display()));
    }
    Ok(path)
}

fn transform_image(input: &Path, output: &Path, request: &ImageRequest) -> Result<(), String> {
    let reader = ImageReader::open(input)
        .map_err(|error| format!("No se pudo abrir {}: {error}", input.display()))?
        .with_guessed_format()
        .map_err(|error| format!("No se pudo detectar el formato de {}: {error}", input.display()))?;
    let (source_width, source_height) = reader
        .into_dimensions()
        .map_err(|error| format!("No se pudieron leer las dimensiones de {}: {error}", input.display()))?;
    validate_dimensions(source_width, source_height)?;

    let reader = ImageReader::open(input)
        .map_err(|error| format!("No se pudo abrir {}: {error}", input.display()))?
        .with_guessed_format()
        .map_err(|error| format!("No se pudo detectar el formato de {}: {error}", input.display()))?;
    let mut image = reader
        .decode()
        .map_err(|error| format!("No se pudo decodificar {}: {error}", input.display()))?;

    let dimensions = match (request.width, request.height) {
        (Some(width), Some(height)) => Some((width, height)),
        (Some(width), None) => Some((
            width,
            ((u64::from(source_height) * u64::from(width) / u64::from(source_width)).max(1)) as u32,
        )),
        (None, Some(height)) => Some((
            ((u64::from(source_width) * u64::from(height) / u64::from(source_height)).max(1)) as u32,
            height,
        )),
        (None, None) => None,
    };
    if let Some((width, height)) = dimensions {
        validate_dimensions(width, height)?;
        image = image.resize(width, height, FilterType::Lanczos3);
    }

    if matches!(request.format, OutputFormat::Jpg) {
        let rgb = image.to_rgb8();
        let file = fs::File::create(output)
            .map_err(|error| format!("No se pudo crear {}: {error}", output.display()))?;
        JpegEncoder::new_with_quality(file, request.quality)
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|error| format!("No se pudo guardar {}: {error}", output.display()))?;
    } else {
        image
            .save_with_format(output, request.format.encoding_format())
            .map_err(|error| format!("No se pudo guardar {}: {error}", output.display()))?;
    }
    Ok(())
}

fn output_path(input: &Path, output_dir: &Path, format: &OutputFormat) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let base = format!("{stem}_converted");
    let extension = format.extension();
    let mut output = output_dir.join(format!("{base}.{extension}"));
    let mut suffix = 2;
    while output.exists() {
        output = output_dir.join(format!("{base}_{suffix}.{extension}"));
        suffix += 1;
    }
    output
}

impl OutputFormat {
    fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Gif => "gif",
        }
    }

    fn encoding_format(&self) -> EncodingFormat {
        match self {
            Self::Png => EncodingFormat::Png,
            Self::Jpg => EncodingFormat::Jpeg,
            Self::Webp => EncodingFormat::WebP,
            Self::Bmp => EncodingFormat::Bmp,
            Self::Tiff => EncodingFormat::Tiff,
            Self::Gif => EncodingFormat::Gif,
        }
    }
}

fn emit_progress(
    app: &AppHandle,
    job_id: &str,
    current: usize,
    total: usize,
    percent: u8,
    message: String,
) {
    let _ = app.emit(
        "task-progress",
        ProgressUpdate {
            job_id: job_id.into(),
            current,
            total,
            percent,
            message,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_png_to_jpg_and_preserves_aspect_ratio_when_resizing() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let input = directory.path().join("source.png");
        let output = directory.path().join("result.jpg");
        image::RgbImage::from_pixel(12, 6, image::Rgb([30, 120, 200]))
            .save(&input)
            .expect("source image");
        let request = ImageRequest {
            job_id: "test".into(),
            files: vec![input.to_string_lossy().into_owned()],
            output_dir: None,
            format: OutputFormat::Jpg,
            quality: 90,
            width: Some(4),
            height: None,
        };

        transform_image(&input, &output, &request).expect("converted image");

        let dimensions = ImageReader::open(output)
            .expect("output image")
            .into_dimensions()
            .expect("output dimensions");
        assert_eq!(dimensions, (4, 2));
    }
}
