//! The web app can launch OpenLark. Never parse a server, path, token or CLI
//! option from an untrusted link. On macOS Launch Services opens the bundle.
pub fn region(link: &str) -> Option<&'static str> {
    match link {
        "openlark://open/cn" => Some("https://ol.zseven.cn"),
        "openlark://open/global" => Some("https://ol.zseven.tech"),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
pub fn register() {
    use std::{os::windows::process::CommandExt, process::Command};
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(path) = exe.to_str() else { return };
    let key = r"HKCU\Software\Classes\openlark";
    let write = |sub: &str, name: Option<&str>, value: &str| {
        let mut cmd = Command::new("reg.exe");
        cmd.creation_flags(0x08000000)
            .arg("add")
            .arg(format!("{key}{sub}"));
        if let Some(name) = name {
            cmd.args(["/v", name]);
        } else {
            cmd.arg("/ve");
        }
        let _ = cmd.args(["/t", "REG_SZ", "/d", value, "/f"]).output();
    };
    write("", None, "URL:OpenLark");
    write("", Some("URL Protocol"), "");
    write(
        r"\shell\open\command",
        None,
        &format!(r#""{path}" --open-link "%1""#),
    );
}

#[cfg(target_os = "linux")]
pub fn register() {
    use std::{env, fs, process::Command};
    let Ok(exe) = env::current_exe() else { return };
    let Some(path) = exe.to_str() else { return };
    if path.contains(['\n', '\r', '%', '"', '\\', '$', '`']) {
        return;
    }
    let Some(dir) = env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".local/share")))
    else {
        return;
    };
    let dir = dir.join("applications");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let name = "dev.openlark.desktop-url.desktop";
    let entry=format!("[Desktop Entry]\nType=Application\nName=OpenLark\nNoDisplay=true\nExec=\"{path}\" --open-link %u\nMimeType=x-scheme-handler/openlark;\n");
    if fs::read_to_string(dir.join(name)).ok().as_ref() == Some(&entry) {
        return;
    }
    if fs::write(dir.join(name), entry).is_ok() {
        let _ = Command::new("xdg-mime")
            .args(["default", name, "x-scheme-handler/openlark"])
            .output();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_only_choose_the_two_trusted_regions() {
        assert_eq!(region("openlark://open/cn"), Some("https://ol.zseven.cn"));
        assert_eq!(
            region("openlark://open/global"),
            Some("https://ol.zseven.tech")
        );
        for value in [
            "openlark://open/cn?token=anything",
            "openlark://open/elsewhere",
            "--server",
            "openlark://open/global#foo",
        ] {
            assert!(region(value).is_none())
        }
    }
}
