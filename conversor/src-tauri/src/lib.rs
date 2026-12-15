mod commands;
mod images;
mod media;
mod pdf;
mod text;

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::pick_files,
            commands::pick_output_folder,
            commands::open_output_folder,
            images::convert_images,
            media::convert_media,
            pdf::process_pdf,
            text::convert_text
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalShift");
}

