//! Only hashes and bounded sanitized receipts leave the native file picker.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
pub fn handle(op: &str, data: Value) -> Result<Value, String> {
    let dialog = rfd::FileDialog::new();
    let (name, ext, cap) = match op {
        "proposal" => {
            let Some(path) = dialog
                .set_file_name("openlark-proposal.json")
                .add_filter("JSON", &["json"])
                .save_file()
            else {
                return Ok(Value::Null);
            };
            let bytes = serde_json::to_vec_pretty(&data).map_err(|_| "Invalid proposal")?;
            let mut file =
                tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid destination")?)
                    .map_err(|_| "Cannot create file")?;
            file.write_all(&bytes)
                .and_then(|_| file.as_file().sync_all())
                .map_err(|_| "Save failed")?;
            file.persist(path).map_err(|_| "Could not finish saving")?;
            return Ok(json!({"saved":true}));
        }
        "patch" => ("Git diff", vec!["patch", "diff"], 1_048_576),
        "receipt" => ("JSON", vec!["json"], 16_384),
        _ => return Err("Unknown action".into()),
    };
    let Some(path) = dialog.add_filter(name, &ext).pick_file() else {
        return Ok(Value::Null);
    };
    if !path.is_file() || path.is_symlink() {
        return Err("Choose a regular file".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| "Cannot read file")?
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Read error")?;
    if bytes.is_empty() || bytes.len() > cap as usize {
        return Err("Invalid size".into());
    }
    Ok(if op == "patch" {
        json!({"hash":hex::encode(Sha256::digest(&bytes))})
    } else {
        json!({"text":String::from_utf8(bytes).map_err(|_|"Invalid receipt encoding")?})
    })
}
