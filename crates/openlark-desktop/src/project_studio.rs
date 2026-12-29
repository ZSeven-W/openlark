//! Write a reviewed research artifact only through the native save dialog.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::io::Write;

pub fn handle(op: &str, data: Value) -> Result<Value, String> {
    let ext = match (op, data["format"].as_str()) {
        ("save", Some(ext @ ("md" | "pdf" | "pptx"))) => ext,
        _ => return Err("Unsupported research export".into()),
    };
    let encoded = data["bytes"].as_str().ok_or("Missing output")?;
    if encoded.len() > 28 * 1024 * 1024 {
        return Err("Export too large".into());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| "Invalid export")?;
    if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 {
        return Err("Invalid output size".into());
    }
    let Some(file) = rfd::FileDialog::new()
        .add_filter(ext.to_ascii_uppercase(), &[ext])
        .set_file_name(format!("OpenLark-Studio.{ext}"))
        .save_file()
    else {
        return Ok(json!({"saved":false}));
    };
    if !file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Choose a filename ending in .{ext}"));
    }
    let mut writer = tempfile::NamedTempFile::new_in(file.parent().ok_or("Invalid destination")?)
        .map_err(|_| "Cannot create output file")?;
    writer
        .write_all(&bytes)
        .and_then(|_| writer.as_file().sync_all())
        .map_err(|_| "Cannot write research file")?;
    writer
        .persist(file)
        .map_err(|_| "Cannot finish saving research file")?;
    Ok(json!({"saved":true,"format":ext}))
}
