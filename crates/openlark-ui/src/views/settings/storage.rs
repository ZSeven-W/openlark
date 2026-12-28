//! Account usage is supplied by the authenticated host on both platforms.
#[derive(Default)]
pub struct HostedPanel {
    pub photo: Option<(u64, std::sync::Arc<[u8]>)>,
    pub email: String,
    pub used: u64,
    pub limit: u64,
    pub files: Option<Vec<(String, u64)>>,
    pub file_action: Option<(usize, bool)>,
}

pub(crate) fn size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else {
        format!("{:.0} GB", bytes as f64 / 1073741824.)
    }
}
