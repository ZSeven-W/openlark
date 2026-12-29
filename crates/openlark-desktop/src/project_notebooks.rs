//! Local file and explicitly authorized source operations, in the host worker.
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{blocking::Client, redirect::Policy, Url};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    time::Duration,
};

pub fn handle(op: &str, data: Value) -> Result<Value, String> {
    match op {
        "files" | "folder" => {
            let mut result = crate::project_formats::handle(op, Value::Null, None)?;
            if op == "folder" {
                if let Some(files) = result["files"].as_array_mut() {
                    files.retain(|f| {
                        f["path"].as_str().is_some_and(|p| {
                            let path = p.to_ascii_lowercase();
                            path.ends_with(".md") || path.ends_with(".markdown")
                        })
                    })
                }
            }
            Ok(result)
        }
        "save" => {
            let name = data["path"]
                .as_str()
                .and_then(|v| v.rsplit('/').next())
                .filter(|v| {
                    !v.is_empty()
                        && !v.starts_with('.')
                        && !v.contains(['\\', ':'])
                        && !v.chars().any(char::is_control)
                })
                .ok_or("Invalid name")?;
            let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else {
                return Ok(Value::Null);
            };
            let bytes = STANDARD
                .decode(data["data"].as_str().ok_or("No source data")?)
                .map_err(|_| "Invalid data")?;
            let mut out =
                tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid destination")?)
                    .map_err(|_| "Cannot create file")?;
            out.write_all(&bytes)
                .and_then(|_| out.as_file().sync_all())
                .map_err(|_| "Cannot save file")?;
            out.persist(path).map_err(|_| "Cannot save file")?;
            Ok(Value::Null)
        }
        "capture" | "recognize" => request(op, &data),
        "play" => play(&data),
        _ => Err("Unknown notebook action".into()),
    }
}

fn request(op: &str, data: &Value) -> Result<Value, String> {
    let url =
        Url::parse(data["url"].as_str().unwrap_or_default()).map_err(|_| "Enter an HTTPS URL")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Use a credential-free HTTPS address".into());
    }
    let client = Client::builder()
        .redirect(Policy::none())
        .https_only(true)
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "Cannot initialize HTTPS")?;
    let req = if op == "capture" {
        client.get(url)
    } else {
        let req = client.post(url).json(&data["request"]);
        match data["key"].as_str().filter(|s| !s.is_empty()) {
            Some(key) => req.bearer_auth(key),
            None => req,
        }
    };
    let res = req.send().map_err(|_| "Request failed")?;
    if !res.status().is_success() {
        return Err(format!("Request failed · HTTP {}", res.status().as_u16()));
    }
    if op == "capture"
        && !matches!(
            res.headers()
                .get("content-type")
                .and_then(|s| s.to_str().ok())
                .unwrap_or_default()
                .split(';')
                .next()
                .unwrap_or_default()
                .trim(),
            "text/html" | "text/plain" | "application/xhtml+xml"
        )
    {
        return Err("Expected an HTML page".into());
    }
    let mut out = vec![];
    res.take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(|_| "Incomplete response")?;
    if out.len() > 2 * 1024 * 1024 {
        return Err("Response exceeds 2 MiB".into());
    }
    if op == "capture" {
        Ok(json!({"files":[{"path":data["name"],"data":STANDARD.encode(&out)}],"errors":[]}))
    } else {
        let mut parsed: Value = serde_json::from_slice(&out).map_err(|_| "Invalid response")?;
        Ok(
            json!({"text":parsed["text"].take(),"pages":parsed["pages"].take(),"segments":parsed["segments"].take()}),
        )
    }
}

// Only fixed demuxers are allowed. No playlists, arbitrary paths, shell or
// network protocols. The private clip is removed once the local player exits.
fn clip(data: &Value) -> Result<(&'static str, u64, u64, Vec<u8>), String> {
    let format = match data["ext"].as_str().unwrap_or_default() {
        "wav" => "wav",
        "mp3" => "mp3",
        "opus" | "ogg" => "ogg",
        "m4a" | "mov" | "mp4" => "mov",
        "webm" => "matroska",
        _ => return Err("Unsupported media type".into()),
    };
    let start = data["start"].as_u64().ok_or("Missing cue")?;
    let end = data["end"].as_u64().ok_or("Missing cue")?;
    if start >= end || end > 3_600_000_000 || end - start > 60_000 {
        return Err("Invalid clip length".into());
    }
    let raw = data["data"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 27_962_028)
        .ok_or("Invalid clip")?;
    let bytes = STANDARD.decode(raw).map_err(|_| "Invalid media")?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("Media too large".into());
    }
    Ok((format, start, end - start, bytes))
}

fn play(data: &Value) -> Result<Value, String> {
    use std::process::{Command, Stdio};
    let (format, start, duration, bytes) = clip(data)?;
    let dir = tempfile::tempdir().map_err(|_| "Cannot create private media folder")?;
    let input = dir.path().join("excerpt");
    std::fs::write(&input, bytes).map_err(|_| "Cannot prepare local media")?;
    let status = Command::new("ffplay")
        .env_remove("FFREPORT")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-autoexit",
            "-protocol_whitelist",
            "file",
            "-f",
            format,
            "-ss",
        ])
        .arg(format!("{start}ms"))
        .arg("-t")
        .arg(format!("{duration}ms"))
        .arg("-i")
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "本机播放需要 ffplay · Install ffplay to play local clips")?;
    if !status.success() {
        return Err("无法播放本机片段 · Unable to play local media".into());
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_only_allows_bounded_local_formats() {
        let mut data = json!({"ext":"wav","start":1200,"end":2500,"data":"YWJj"});
        let (format, start, duration, _) = clip(&data).unwrap();
        assert_eq!((format, start, duration), ("wav", 1200, 1300));
        for ext in ["m3u8", "concat", "https", "../outside.wav", ""] {
            data["ext"] = json!(ext);
            assert!(clip(&data).is_err());
        }
        data["ext"] = json!("wav");
        for end in [0, 1200, 61201, u64::MAX] {
            data["end"] = json!(end);
            assert!(clip(&data).is_err());
        }
    }
}
