//! User-selected Markdown folder. The root is retained only by this window.
//! Every write requires a fresh explicit confirmation and the inspected bytes.
use openlark_core::vault::{self, File};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Port {
    root: Option<PathBuf>,
}

fn text(path: &Path) -> Result<String, String> {
    let mut body = String::new();
    fs::File::open(path)
        .map_err(|_| "无法打开该文件")?
        .take(vault::FILE_LIMIT as u64 + 1)
        .read_to_string(&mut body)
        .map_err(|_| "文件不是有效 UTF-8 文本")?;
    if body.len() > vault::FILE_LIMIT || body.contains('\0') {
        return Err("文件过大或不是纯文本".into());
    }
    Ok(body)
}

fn scan(root: &Path) -> Result<Vec<File>, String> {
    let mut dirs = vec![root.to_owned()];
    let mut files = Vec::new();
    let mut total = 0;
    let mut visited = 0;
    while let Some(folder) = dirs.pop() {
        if !fs::symlink_metadata(&folder).is_ok_and(|s| s.is_dir()) {
            return Err("目录已变动，请重新选择".into());
        }
        for item in fs::read_dir(folder).map_err(|_| "无法读取目录")? {
            visited += 1;
            if visited > 50_000 {
                return Err("目录过大，请选择一个子目录".into());
            }
            let item = item.map_err(|_| "无法读取目录项")?;
            let Some(name) = item.file_name().to_str().map(String::from) else {
                continue;
            };
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            let path = item.path();
            let kind = item.file_type().map_err(|_| "无法确定文件类型")?;
            if kind.is_dir() {
                if path.strip_prefix(root).unwrap().components().count() > 48 {
                    return Err("目录嵌套过深".into());
                }
                dirs.push(path);
            } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".md") {
                let relative = path.strip_prefix(root).map_err(|_| "无效目录")?;
                let path_name = relative
                    .to_str()
                    .ok_or("无效路径")?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                if !vault::allowed(&path_name) {
                    continue;
                }
                if fs::canonicalize(&path).ok().as_deref() != Some(path.as_path()) {
                    return Err("文件在扫描时已移动".into());
                }
                let body = text(&path)?;
                total += body.len();
                if total > vault::TOTAL_LIMIT || files.len() >= vault::MAX_FILES {
                    return Err("请缩小导入的文件夹范围".into());
                }
                files.push(File {
                    path: path_name,
                    body,
                });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}
fn check(root: &Path, relative: &str, old: &str) -> Result<PathBuf, String> {
    if !vault::allowed(relative) {
        return Err("无效文件名".into());
    }
    let path = root.join(relative);
    let resolved = fs::canonicalize(&path).map_err(|_| "文件已移动，请重新比较")?;
    if resolved != path || !resolved.starts_with(root) || !resolved.is_file() {
        return Err("不允许写入链接或目录外的文件".into());
    }
    if vault::fingerprint(&text(&resolved)?) != old {
        return Err("文件已被修改，请先比较".into());
    }
    Ok(resolved)
}
impl Port {
    pub fn handle(&mut self, op: &str, data: Value) -> Result<Value, String> {
        match op {
            "clipboard" => {
                let text = arboard::Clipboard::new()
                    .and_then(|mut c| c.get_text())
                    .map_err(|_| "剪贴板中没有文本")?;
                if text.len() > vault::FILE_LIMIT {
                    return Err("剪贴板内容过长".into());
                }
                Ok(json!(text))
            }
            "open" => {
                let Some(dir) = FileDialog::new()
                    .set_title("OpenLark · 只读预览 Markdown 文件夹")
                    .pick_folder()
                else {
                    return Ok(Value::Null);
                };
                let root = fs::canonicalize(dir).map_err(|_| "无法访问所选文件夹")?;
                let files = scan(&root)?;
                let value = json!(files);
                vault::Library::read(files)?;
                self.root = Some(root);
                Ok(value)
            }
            "scan" => Ok(json!(scan(self.root.as_ref().ok_or("请先选择目录")?)?)),
            "write" => {
                let root = self.root.as_ref().ok_or("请先选择目录")?;
                let rel = data["path"].as_str().ok_or("无效路径")?;
                let previous = data["before"].as_str().ok_or("无效版本")?;
                let path = check(root, rel, previous)?;
                let body = data["body"].as_str().ok_or("无效正文")?;
                if body.len() > vault::FILE_LIMIT || body.contains('\0') {
                    return Err("无效正文或内容过长".into());
                }
                if MessageDialog::new().set_title("OpenLark · 写回 Markdown")
                    .set_description(format!("确认用已预览的内容替换以下文件？\n{}\n仅替换该文件，不写入历史、评论或账号信息。",path.display()))
                    .set_buttons(MessageButtons::OkCancel).show()!=MessageDialogResult::Ok{return Ok(Value::Null)}
                let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效目录")?)
                    .map_err(|_| "目录不可写")?;
                tmp.write_all(body.as_bytes()).map_err(|_| "写入失败")?;
                tmp.as_file().sync_all().map_err(|_| "文件同步失败")?;
                let perms = fs::metadata(&path).map_err(|_| "文件已移动")?.permissions();
                tmp.as_file()
                    .set_permissions(perms)
                    .map_err(|_| "无法保留文件权限")?;
                check(root, rel, previous)?;
                tmp.persist(&path).map_err(|_| "文件写入失败，原文件保留")?;
                Ok(data)
            }
            _ => Err("未知操作".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_vault_is_read_only_until_authorized_and_must_match_preview() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("note.md"), "a").unwrap();
        fs::write(root.join(".secret.md"), "private").unwrap();
        fs::create_dir(root.join(".settings")).unwrap();
        fs::write(root.join(".settings/other.md"), "hidden").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("note.md"), root.join("other.md")).unwrap();
        assert_eq!(scan(&root).unwrap().len(), 1);
        assert!(check(&root, "note.md", &vault::fingerprint("a")).is_ok());
        assert!(check(&root, "../note.md", &vault::fingerprint("a")).is_err());
        fs::write(root.join("note.md"), "b").unwrap();
        assert!(check(&root, "note.md", &vault::fingerprint("a")).is_err());
    }
}
