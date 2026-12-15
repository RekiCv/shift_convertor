# LocalShift

Tauri v2 desktop application for converting files and processing PDFs locally. The app does not create accounts, track analytics, or make network requests during use.

## Structure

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

## Build Requirements

- Stable Rust and Cargo.
- Tauri CLI v2 (`cargo install tauri-cli --version "^2"`).
- On Linux, Tauri/WebKitGTK and GTK build dependencies required by Tauri.
- On Windows, Microsoft C++ build tools and WebView2 Runtime.
- FFmpeg and ffprobe in `PATH` for video and audio.
- qpdf in `PATH` for encrypting, decrypting, merging, and splitting PDFs.
- Ghostscript in `PATH` for compressing PDFs and optimizing their images.

From the project folder, compile and start in development mode with `cargo tauri dev`; build installers for the current platform with `cargo tauri build`.

The FFmpeg, qpdf, and Ghostscript engines are detected in the system `PATH` and are not downloaded or communicated with external services. PDF passwords are passed to qpdf via a temporary file, not as process arguments. Each tool's availability depends on it being installed locally.

## Features

- Batch video and audio, with FFmpeg progress, remux with fallback

## The web has been developed with AI help
