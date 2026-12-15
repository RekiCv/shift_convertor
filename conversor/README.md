# LocalShift

Aplicación de escritorio Tauri v2 para convertir archivos y procesar PDF localmente. La aplicación no crea cuentas, no registra analíticas y no realiza solicitudes de red durante su uso.

## Estructura

```text
conversor/
├── src-tauri/
│   ├── Cargo.toml
│   ├── build.rs
│   ├── tauri.conf.json
│   ├── icons/
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── commands.rs
│       ├── images.rs
│       ├── media.rs
│       ├── pdf.rs
│       └── text.rs
└── frontend/
    ├── index.html
    ├── styles.css
    └── app.js
```

## Requisitos para compilar

- Rust estable y Cargo.
- Tauri CLI v2 (`cargo install tauri-cli --version "^2"`).
- En Linux, dependencias de compilación de Tauri/WebKitGTK y GTK requeridas por Tauri.
- En Windows, herramientas de compilación de Microsoft C++ y WebView2 Runtime.
- FFmpeg y ffprobe en `PATH` para vídeo y audio.
- qpdf en `PATH` para cifrar, descifrar, unir y dividir PDF.
- Ghostscript en `PATH` para comprimir PDF y optimizar sus imágenes.

Desde la carpeta del proyecto, compila e inicia en modo desarrollo con `cargo tauri dev`; genera instaladores para la plataforma actual con `cargo tauri build`.

Los motores FFmpeg, qpdf y Ghostscript se detectan en el `PATH` del sistema y no se descargan ni se comunican con servicios externos. Las contraseñas PDF se entregan a qpdf mediante un archivo temporal, no como argumentos del proceso. La disponibilidad de cada herramienta depende de que esté instalada localmente.

## Funcionalidades

- Vídeo y audio por lotes, con progreso de FFmpeg, remux con fallback, recorte, escalado, normalización y opciones de calidad.
- Imágenes por lotes en PNG, JPG, WebP, BMP, TIFF y GIF, con redimensionado proporcional y control de calidad JPG; todo mediante el crate local `image`.
- PDF local con cifrado AES-256, descifrado, combinación, extracción de rangos/separación por página y recompresión mediante Ghostscript.
- Texto y datos: Markdown/HTML, JSON/YAML, JSON/CSV y limpieza/formateo de texto.
- Arrastrar y soltar, selección de carpeta de destino y acceso a la carpeta al terminar.

