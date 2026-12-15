use pulldown_cmark::{html, Options, Parser};
use serde::Deserialize;
use serde_json::{Map, Value};
use tauri::command;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRequest {
    pub input: String,
    pub from: TextFormat,
    pub to: TextFormat,
    #[serde(default)]
    pub minify: bool,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TextFormat {
    Markdown,
    Html,
    Json,
    Yaml,
    Csv,
    Txt,
}

#[command]
pub fn convert_text(request: TextRequest) -> Result<String, String> {
    if request.from == request.to {
        return clean_text(&request.input, request.minify, request.to == TextFormat::Json);
    }
    match (&request.from, &request.to) {
        (TextFormat::Markdown, TextFormat::Html) => {
            let parser = Parser::new_ext(&request.input, Options::all());
            let mut output = String::new();
            html::push_html(&mut output, parser);
            Ok(output)
        }
        (TextFormat::Html, TextFormat::Markdown) => Ok(html2md::parse_html(&request.input)),
        (TextFormat::Json, TextFormat::Yaml) => {
            let value: Value = serde_json::from_str(&request.input).map_err(|e| format!("JSON no válido: {e}"))?;
            serde_yaml::to_string(&value).map_err(|e| format!("No se pudo generar YAML: {e}"))
        }
        (TextFormat::Yaml, TextFormat::Json) => {
            let value: Value = serde_yaml::from_str(&request.input).map_err(|e| format!("YAML no válido: {e}"))?;
            serialize_json(&value, request.minify)
        }
        (TextFormat::Json, TextFormat::Csv) => json_to_csv(&request.input),
        (TextFormat::Csv, TextFormat::Json) => csv_to_json(&request.input, request.minify),
        (TextFormat::Txt, TextFormat::Txt) => clean_text(&request.input, request.minify, false),
        _ => Err("Esa combinación de formatos no está disponible.".into()),
    }
}

fn clean_text(input: &str, minify: bool, json: bool) -> Result<String, String> {
    let input = input.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let normalized = input
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    if json {
        let value: Value = serde_json::from_str(&normalized).map_err(|e| format!("JSON no válido: {e}"))?;
        serialize_json(&value, minify)
    } else {
        Ok(normalized)
    }
}

fn serialize_json(value: &Value, minify: bool) -> Result<String, String> {
    if minify {
        serde_json::to_string(value).map_err(|e| format!("No se pudo serializar JSON: {e}"))
    } else {
        serde_json::to_string_pretty(value).map_err(|e| format!("No se pudo serializar JSON: {e}"))
    }
}

fn json_to_csv(input: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(input).map_err(|e| format!("JSON no válido: {e}"))?;
    let rows = value.as_array().ok_or("JSON → CSV requiere un array de objetos.")?;
    let mut headers = Vec::<String>::new();
    for row in rows {
        let object = row.as_object().ok_or("Cada elemento del array debe ser un objeto JSON.")?;
        for key in object.keys() {
            if !headers.contains(key) {
                headers.push(key.clone());
            }
        }
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&headers).map_err(|e| format!("No se pudo escribir CSV: {e}"))?;
    for row in rows {
        let object = row.as_object().expect("objects validated above");
        let values = headers
            .iter()
            .map(|header| object.get(header).map(csv_value).unwrap_or_default())
            .collect::<Vec<_>>();
        writer.write_record(values).map_err(|e| format!("No se pudo escribir CSV: {e}"))?;
    }
    let bytes = writer.into_inner().map_err(|e| format!("No se pudo finalizar CSV: {e}"))?;
    String::from_utf8(bytes).map_err(|e| format!("CSV no está en UTF-8: {e}"))
}

fn csv_to_json(input: &str, minify: bool) -> Result<String, String> {
    let mut reader = csv::Reader::from_reader(input.as_bytes());
    let headers = reader.headers().map_err(|e| format!("CSV no válido: {e}"))?.clone();
    let mut rows = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|e| format!("CSV no válido: {e}"))?;
        let mut object = Map::new();
        for (index, header) in headers.iter().enumerate() {
            object.insert(header.to_string(), Value::String(row.get(index).unwrap_or("").to_string()));
        }
        rows.push(Value::Object(object));
    }
    serialize_json(&Value::Array(rows), minify)
}

fn csv_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(value) => value.clone(),
        _ => value.to_string(),
    }
}
