//! Native lesson playback and export. Commands are fixed by the app. The
//! reviewed narration travels in private temporary files, never in argv.
use base64::{engine::general_purpose::STANDARD, Engine};
use openlark_core::hub::media::Cue;
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

const RATE: u32 = 22050;
const MAX_SECONDS: usize = 600;
const AUDIO_ERROR: &str =
    "无法使用本地语音，请安装对应语言的系统语音 · Install a local system voice (Linux: espeak-ng)";
const VIDEO_ERROR: &str = "需要支持字幕和 H.264 的 FFmpeg · Install FFmpeg with libass and H.264";
const WRITE_ERROR: &str = "文件写入失败 · Could not write file";

fn exec(cmd: &mut Command, dir: &Path, error: &str) -> Result<(), String> {
    let status = cmd
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if status.is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(error.into())
    }
}

#[cfg(target_os = "macos")]
fn synth(dir: &Path, zh: bool, voice: usize, play: bool) -> Result<(), String> {
    let preferred = match (zh, voice == 0) {
        (true, true) => "Tingting",
        (true, false) => "Eddy",
        (false, true) => "Samantha",
        (false, false) => "Daniel",
    };
    let mut cmd = Command::new("/usr/bin/say");
    let available = Command::new("/usr/bin/say").args(["-v", "?"]).output().ok();
    let name = available.as_ref().and_then(|output| {
        std::str::from_utf8(&output.stdout)
            .ok()?
            .lines()
            .find_map(|l| {
                let raw = l.split('#').next()?.trim();
                let (name, lang) = raw.rsplit_once(char::is_whitespace)?;
                (name.starts_with(preferred)
                    && (lang == "zh_CN" && zh || !zh && lang.starts_with("en_")))
                .then(|| name.trim())
            })
    });
    if let Some(name) = name {
        cmd.args(["-v", name]);
    }
    cmd.args([
        "-r",
        if voice == 0 { "172" } else { "158" },
        "-f",
        "line.txt",
    ]);
    if !play {
        cmd.args([
            "--file-format=WAVE",
            "--data-format=LEI16@22050",
            "-o",
            "line.wav",
        ]);
    }
    exec(&mut cmd, dir, AUDIO_ERROR)
}

#[cfg(windows)]
fn synth(dir: &Path, zh: bool, voice: usize, play: bool) -> Result<(), String> {
    // No user text is ever parsed as a command.
    let script = r#"
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$s=New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
  $v=@($s.GetInstalledVoices() | Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.Name.StartsWith($env:OL_LANG)})
  if ($v.Count -gt 0) { $s.SelectVoice($v[([int]$env:OL_SPEAKER % $v.Count)].VoiceInfo.Name) }
  if ($env:OL_PLAY -ne '1') {
    $format=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(22050,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono)
    $s.SetOutputToWaveFile([IO.Path]::GetFullPath('line.wav'),$format)
  }
  $s.Rate = -1 * [int]$env:OL_SPEAKER
  $s.Speak([IO.File]::ReadAllText([IO.Path]::GetFullPath('line.txt'),[Text.Encoding]::UTF8))
} finally { $s.Dispose() }
"#;
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("OL_LANG", if zh { "zh" } else { "en" })
        .env("OL_SPEAKER", voice.to_string())
        .env("OL_PLAY", if play { "1" } else { "0" });
    exec(&mut cmd, dir, AUDIO_ERROR)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn synth(dir: &Path, zh: bool, voice: usize, play: bool) -> Result<(), String> {
    let mut cmd = Command::new("espeak-ng");
    let name = match (zh, voice == 0) {
        (true, true) => "cmn+f3",
        (true, false) => "cmn+m3",
        (false, true) => "en-us+f3",
        (false, false) => "en-gb+m3",
    };
    cmd.args(["-v", name, "-f", "line.txt"]);
    if !play {
        cmd.args(["-w", "line.wav"]);
    }
    exec(&mut cmd, dir, AUDIO_ERROR)
}

fn line(dir: &Path, text: &str, voice: usize, zh: bool, play: bool) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 2048 || voice > 1 {
        return Err("Invalid speech request".into());
    }
    // Disable embedded speech directives where supported by a system engine.
    fs::write(
        dir.join("line.txt"),
        text.replace(['[', ']', '<', '>'], " "),
    )
    .map_err(|_| WRITE_ERROR)?;
    synth(dir, zh, voice, play)
}

fn pcm(wav: &[u8]) -> Option<&[u8]> {
    if wav.get(0..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut matched = false;
    while at + 8 <= wav.len() {
        let tag = &wav[at..at + 4];
        let size = u32::from_le_bytes(wav[at + 4..at + 8].try_into().ok()?) as usize;
        at += 8;
        let chunk = wav.get(at..at.checked_add(size)?)?;
        if tag == b"fmt " && size >= 16 {
            matched = chunk[..4] == [1, 0, 1, 0]
                && chunk[4..8] == RATE.to_le_bytes()
                && chunk[14..16] == [16, 0];
        } else if matched && tag == b"data" && size >= 2 && size.is_multiple_of(2) {
            return Some(chunk);
        }
        at += size + (size & 1);
    }
    None
}

fn wave(samples: &[u8]) -> Vec<u8> {
    let n = samples.len() as u32;
    let mut wav = Vec::with_capacity(samples.len() + 44);
    wav.extend(b"RIFF");
    wav.extend((n + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend(n.to_le_bytes());
    wav.extend(samples);
    wav
}

fn narrate(dir: &Path, cues: &mut [Cue], zh: bool) -> Result<Vec<u32>, String> {
    let mut samples = Vec::new();
    let mut durations = Vec::new();
    let mut end = 0u32;
    for cue in cues {
        line(dir, &cue.text, cue.voice, zh, false)?;
        let bytes = fs::read(dir.join("line.wav")).map_err(|_| AUDIO_ERROR)?;
        let data = pcm(&bytes).ok_or(AUDIO_ERROR)?;
        samples.extend_from_slice(data);
        samples.resize(samples.len() + RATE as usize / 5 * 2, 0);
        if samples.len() > MAX_SECONDS * RATE as usize * 2 {
            return Err("Maximum duration is ten minutes".into());
        }
        let start = end;
        end = (samples.len() as u64 * 1000 / (RATE as u64 * 2)) as u32;
        cue.start_ms = start;
        cue.end_ms = end;
        durations.push(end - start);
    }
    fs::write(dir.join("lesson.wav"), wave(&samples)).map_err(|_| WRITE_ERROR)?;
    Ok(durations)
}

fn ass_time(ms: u32) -> String {
    format!(
        "{}:{:02}:{:02}.{:02}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        (ms / 10) % 100
    )
}
fn subtitle(text: &str, budget: usize, max_lines: usize) -> String {
    let mut n = 0;
    let mut count = 1;
    let mut output = String::new();
    for c in text.chars() {
        let width = if c.is_ascii() { 1 } else { 2 };
        if n + width > budget {
            if count == max_lines {
                output.push('…');
                break;
            }
            output.push_str("\\N");
            count += 1;
            n = 0;
        }
        n += width;
        output.push(match c {
            '{' => '｛',
            '}' => '｝',
            '\\' => '／',
            c if c.is_control() => ' ',
            other => other,
        });
    }
    output
}

fn storyboard(cues: &[Cue], zh: bool) -> String {
    let mut output = String::from(
        r#"[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720
WrapStyle: 2
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Title,Arial,45,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,0,0,7,80,80,135,1
Style: Body,Arial,39,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,80,80,310,1
Style: Info,Arial,26,&H00F6D1A0,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,80,80,56,1
Style: Source,Arial,23,&H00E3D2BD,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,80,80,570,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"#,
    );
    for (i, cue) in cues.iter().enumerate() {
        let a = ass_time(cue.start_ms);
        let b = ass_time(cue.end_ms);
        let chapter = if zh { "章节" } else { "CHAPTER" };
        let speaker = if cue.voice == 0 { "A" } else { "B" };
        let via = if zh { "来源" } else { "SOURCE" };
        let heading = format!(
            "OpenLark     /     {chapter} {:02}     ·     {speaker}",
            cue.chapter + 1
        );
        let cite = format!("{via}   {}", subtitle(&cue.citation, 71, 2));
        for (kind, label) in [
            ("Info", heading),
            ("Title", subtitle(&cue.title, 40, 2)),
            ("Body", subtitle(&cue.text, 46, 5)),
            ("Source", cite),
        ] {
            output.push_str(&format!("Dialogue: 0,{a},{b},{kind},,0,0,0,,{label}\n"));
        }
        let progress = 1120 * (i + 1) / cues.len();
        output.push_str(&format!(r"Dialogue: 1,{a},{b},Body,,0,0,0,,{{\an7\pos(80,666)\p1\1c&HBBE896&}}m 0 0 l {progress} 0 {progress} 6 0 6
"));
    }
    output
}

fn video(dir: &Path, cues: &[Cue], zh: bool, sound: bool) -> Result<(), String> {
    fs::write(dir.join("lesson.ass"), storyboard(cues, zh)).map_err(|_| WRITE_ERROR)?;
    let end = cues.last().ok_or("No chapters")?.end_ms;
    if end > MAX_SECONDS as u32 * 1000 {
        return Err("Maximum duration is ten minutes".into());
    }
    #[cfg(target_os = "macos")]
    let ffmpeg = ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .unwrap_or("ffmpeg");
    #[cfg(not(target_os = "macos"))]
    let ffmpeg = "ffmpeg";
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=0x132449:s=1280x720:r=15",
    ]);
    if sound {
        cmd.args(["-i", "lesson.wav", "-c:a", "aac"]);
    }
    cmd.args([
        "-t",
        &format!("{:.3}", end as f64 / 1000.),
        "-vf",
        "ass=lesson.ass",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-preset",
        "veryfast",
        "-movflags",
        "+faststart",
        "lesson.mp4",
    ]);
    exec(&mut cmd, dir, VIDEO_ERROR)
}

pub fn handle(op: &str, data: Value) -> Result<Value, String> {
    let zh = data["zh"].as_bool().unwrap_or(false);
    let dir = tempfile::tempdir().map_err(|_| WRITE_ERROR)?;
    let root = dir.path();
    let ext = match op {
        "speak" => {
            line(
                root,
                data["text"].as_str().ok_or("Missing line")?,
                data["voice"].as_u64().unwrap_or(0) as usize,
                zh,
                true,
            )?;
            return Ok(json!(true));
        }
        "markdown" => "md",
        "srt" | "pptx" | "wav" => op,
        "video" | "silent" => "mp4",
        _ => return Err("Unknown media action".into()),
    };
    let Some(path) = rfd::FileDialog::new()
        .add_filter(ext, &[ext])
        .set_file_name(format!("OpenLark-lesson.{ext}"))
        .save_file()
    else {
        return Ok(json!({"saved":false}));
    };
    let mut output = tempfile::NamedTempFile::new_in(path.parent().ok_or(WRITE_ERROR)?)
        .map_err(|_| WRITE_ERROR)?;
    let mut result = json!({"saved":true});
    if matches!(op, "video" | "silent" | "wav") {
        let mut cues: Vec<Cue> =
            serde_json::from_value(data["cues"].clone()).map_err(|_| "Invalid narration")?;
        if cues.is_empty() || cues.len() > 256 {
            return Err("Select fewer chapters".into());
        }
        if op != "silent" {
            result["durations"] = json!(narrate(root, &mut cues, zh)?);
        }
        if op != "wav" {
            video(root, &cues, zh, op == "video")?;
        }
        let mut source =
            fs::File::open(root.join(format!("lesson.{ext}"))).map_err(|_| WRITE_ERROR)?;
        io::copy(&mut source, &mut output).map_err(|_| WRITE_ERROR)?;
    } else {
        let bytes = STANDARD
            .decode(data["data"].as_str().ok_or("Missing content")?)
            .map_err(|_| "Invalid content")?;
        output.write_all(&bytes).map_err(|_| WRITE_ERROR)?;
    }
    output.as_file().sync_all().map_err(|_| WRITE_ERROR)?;
    output.persist(path).map_err(|_| WRITE_ERROR)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_and_captions_are_bounded() {
        let wav = wave(&[3, 0, 5, 0]);
        assert_eq!(pcm(&wav), Some([3, 0, 5, 0].as_slice()));
        assert!(pcm(&wav[..wav.len() - 1]).is_none());
        assert_eq!(ass_time(62_345), "0:01:02.34");
        assert!(!subtitle("{\\\\pos(0,0)}\nDialogue:0", 24, 3).contains('{'));
    }
    #[test]
    #[ignore = "requires FFmpeg and a local speech voice"]
    fn offline_render() {
        let dir = tempfile::tempdir().unwrap();
        let mut cues: Vec<_> = [(0, "优先检查资料。"), (1, "然后回到原文，确认依据。")]
            .into_iter()
            .enumerate()
            .map(|(chapter, (voice, text))| Cue {
                chapter,
                voice,
                text: text.into(),
                title: "本机讲解测试".into(),
                citation: "示例 · 第 2 页".into(),
                start_ms: 0,
                end_ms: 0,
            })
            .collect();
        let durations = narrate(dir.path(), &mut cues, true).unwrap();
        assert!(durations.iter().all(|d| *d > 500));
        video(dir.path(), &cues, true, true).unwrap();
        assert!(dir.path().join("lesson.mp4").metadata().unwrap().len() > 1024);
    }
}
