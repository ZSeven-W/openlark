use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use jian_ui::{
    Color, DisplayMetrics, DisplaySafeArea, Entity, ReservedRegion, WgpuWindowHost,
};
use openlark_core::model::NavModule;
use openlark_ui::app_view::BaseViewMode;
use openlark_ui::block_editor::BlockKind;
use openlark_ui::OpenLarkAppView;

struct FfmpegVideoSink {
    child: Child,
    expected_bytes: usize,
}

impl FfmpegVideoSink {
    fn open(path: &Path, width: u32, height: u32, fps: u32) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let size_arg = format!("{width}x{height}");
        let fps_arg = fps.to_string();
        let child = Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                &size_arg,
                "-r",
                &fps_arg,
                "-i",
                "pipe:0",
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "14",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn ffmpeg video encoder");
        Self {
            child,
            expected_bytes: (width as usize) * (height as usize) * 4,
        }
    }

    fn write_frame(&mut self, rgba: &[u8]) {
        assert_eq!(rgba.len(), self.expected_bytes, "frame buffer size mismatch");
        let stdin = self.child.stdin.as_mut().expect("ffmpeg stdin");
        stdin.write_all(rgba).expect("write frame to ffmpeg");
    }

    fn finish(mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait().expect("wait ffmpeg");
        assert!(status.success(), "ffmpeg exited with {status}");
    }
}

fn spawn_host(
    phys_w: u32,
    phys_h: u32,
    scale: f32,
    metrics: Option<DisplayMetrics>,
) -> (WgpuWindowHost, Entity<OpenLarkAppView>) {
    let mut host = WgpuWindowHost::new_offscreen(phys_w, phys_h, scale)
        .expect("initialize WgpuWindowHost::new_offscreen");
    host.set_clear_color(Color::WHITE);
    host.bind_keys(OpenLarkAppView::default_keybindings());
    if let Some(m) = metrics {
        host.set_display_metrics(m);
    }
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);
    (host, view)
}

fn first_doc_id(host: &WgpuWindowHost, view: &Entity<OpenLarkAppView>, kind: &str) -> Option<u64> {
    host.read_entity(view, |v| {
        v.snapshot
            .docs
            .iter()
            .find(|d| !d.trashed && d.kind == kind)
            .map(|d| d.id)
    })
}

fn duo_folded_metrics() -> DisplayMetrics {
    DisplayMetrics {
        safe_area: DisplaySafeArea::new(0.0, 84.0, 34.0, 0.0),
        corner_safe_area: DisplaySafeArea::new(17.3, 84.0, 34.0, 2.3),
        occlusion_rects: vec![
            ReservedRegion::new(399.67, 29.33, 37.0, 37.0),
            ReservedRegion::new(382.0, 0.0, 84.0, 174.0),
        ],
        division_rects: vec![],
    }
}

fn duo_unfolded_metrics() -> DisplayMetrics {
    DisplayMetrics {
        safe_area: DisplaySafeArea::new(0.0, 84.0, 20.0, 0.0),
        corner_safe_area: DisplaySafeArea::new(10.0, 84.0, 20.0, 10.0),
        occlusion_rects: vec![ReservedRegion::new(884.0, 18.0, 44.0, 80.0)],
        division_rects: vec![],
    }
}

fn record_mobile_doc(out_dir: &Path) {
    let (w, h, scale) = (780, 1688, 2.0);
    let metrics = DisplayMetrics {
        safe_area: DisplaySafeArea::new(47.0, 0.0, 34.0, 0.0),
        corner_safe_area: DisplaySafeArea::new(47.0, 0.0, 34.0, 0.0),
        occlusion_rects: vec![],
        division_rects: vec![],
    };
    let (mut host, view) = spawn_host(w, h, scale, Some(metrics));
    let doc_id = first_doc_id(&host, &view, "doc").unwrap_or(2);
    let typed_chars: Vec<char> = " —— 随时批注，全端实时同步".chars().collect();
    let mut target_block_id: Option<u64> = None;

    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_mobile_doc.mp4"), w, h, 30);
    for frame in 0..120usize {
        if frame == 24 {
            host.update_entity(&view, |v, vcx| {
                v.open_doc(doc_id, vcx);
                let after = v.doc_blocks.last().map(|b| b.id).unwrap_or(0);
                if after > 0 {
                    v.insert_block_after(Some(after), BlockKind::Paragraph, None, vcx);
                }
                if let Some(last) = v.doc_blocks.last_mut() {
                    last.text.clear();
                    last.caret = 0;
                    target_block_id = Some(last.id);
                    v.active_block_id = Some(last.id);
                }
                vcx.notify();
            });
        } else if frame >= 36 && (frame - 36) % 4 == 0 {
            let char_idx = (frame - 36) / 4;
            if let Some(&ch) = typed_chars.get(char_idx) {
                let bid = target_block_id;
                host.update_entity(&view, |v, vcx| {
                    if let Some(id) = bid {
                        if let Some(blk) = v.doc_blocks.iter_mut().find(|b| b.id == id) {
                            let mut buf = [0u8; 4];
                            blk.insert_str(ch.encode_utf8(&mut buf));
                        }
                    }
                    vcx.notify();
                });
            }
        }
        let (_rep, rgba) = host.render_offscreen_rgba8().expect("render mobile frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_mobile_doc.mp4 ({w}x{h})");
}

fn record_desktop_suite(out_dir: &Path) {
    let (w, h, scale) = (1920, 1080, 1.5);
    let (mut host, view) = spawn_host(w, h, scale, None);
    let doc_id = first_doc_id(&host, &view, "doc").unwrap_or(2);
    let typed_chars: Vec<char> = " · 纯 Rust 原生 GPU 零延迟渲染".chars().collect();
    let mut target_block_id: Option<u64> = None;

    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.open_doc(doc_id, vcx);
        let after = v.doc_blocks.last().map(|b| b.id).unwrap_or(0);
        if after > 0 {
            v.insert_block_after(Some(after), BlockKind::Paragraph, None, vcx);
        }
        if let Some(last) = v.doc_blocks.last_mut() {
            last.text.clear();
            last.caret = 0;
            target_block_id = Some(last.id);
            v.active_block_id = Some(last.id);
        }
        vcx.notify();
    });

    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_desktop_suite.mp4"), w, h, 30);
    for frame in 0..225usize {
        if frame < 70 {
            if frame >= 10 && (frame - 10) % 3 == 0 {
                let idx = (frame - 10) / 3;
                if let Some(&ch) = typed_chars.get(idx) {
                    let bid = target_block_id;
                    host.update_entity(&view, |v, vcx| {
                        if let Some(id) = bid {
                            if let Some(blk) = v.doc_blocks.iter_mut().find(|b| b.id == id) {
                                let mut buf = [0u8; 4];
                                blk.insert_str(ch.encode_utf8(&mut buf));
                            }
                        }
                        vcx.notify();
                    });
                }
            }
        } else if frame == 70 {
            host.update_entity(&view, |v, vcx| {
                v.switch_module(NavModule::Sheet);
                v.selected_cell = (1, 1);
                vcx.notify();
            });
        } else if frame == 92 {
            host.update_entity(&view, |v, vcx| {
                v.selected_cell = (2, 2);
                vcx.notify();
            });
        } else if frame == 114 {
            host.update_entity(&view, |v, vcx| {
                v.selected_cell = (3, 3);
                vcx.notify();
            });
        } else if frame == 130 {
            host.update_entity(&view, |v, vcx| {
                v.selected_cell = (4, 2);
                vcx.notify();
            });
        } else if frame == 145 {
            host.update_entity(&view, |v, vcx| {
                v.switch_module(NavModule::Base);
                v.base_mode = BaseViewMode::Grid;
                vcx.notify();
            });
        } else if frame == 175 {
            host.update_entity(&view, |v, vcx| {
                v.base_mode = BaseViewMode::Kanban;
                vcx.notify();
            });
        } else if frame == 202 {
            host.update_entity(&view, |v, vcx| {
                v.base_mode = BaseViewMode::Dashboard;
                vcx.notify();
            });
        }
        let (_rep, rgba) = host.render_offscreen_rgba8().expect("render desktop frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_desktop_suite.mp4 ({w}x{h})");
}

fn record_duo_folded(out_dir: &Path) {
    let (w, h, scale) = (932, 1356, 2.0);
    let (mut host, view) = spawn_host(w, h, scale, Some(duo_folded_metrics()));
    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_duo_folded.mp4"), w, h, 30);
    for frame in 0..60usize {
        if frame == 32 {
            host.update_entity(&view, |v, vcx| {
                v.switch_module(NavModule::Drive);
                vcx.notify();
            });
        }
        let (_rep, rgba) = host
            .render_offscreen_rgba8()
            .expect("render duo folded frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_duo_folded.mp4 ({w}x{h})");
}

fn record_duo_unfolded(out_dir: &Path) {
    let (w, h, scale) = (1426, 1004, 1.5);
    let (mut host, view) = spawn_host(w, h, scale, Some(duo_unfolded_metrics()));
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        vcx.notify();
    });

    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_duo_unfolded.mp4"), w, h, 30);
    for frame in 0..150usize {
        if frame == 38 {
            host.update_entity(&view, |v, vcx| {
                v.active_slide_idx = 1;
                vcx.notify();
            });
        } else if frame == 75 {
            host.update_entity(&view, |v, vcx| {
                v.switch_module(NavModule::Whiteboard);
                v.board_mode_mindmap = false;
                vcx.notify();
            });
        }
        let (_rep, rgba) = host
            .render_offscreen_rgba8()
            .expect("render duo unfolded frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_duo_unfolded.mp4 ({w}x{h})");
}

fn record_desktop_ai(out_dir: &Path) {
    let (w, h, scale) = (1920, 1080, 1.5);
    let (mut host, view) = spawn_host(w, h, scale, None);
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Home);
        vcx.notify();
    });

    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_desktop_ai.mp4"), w, h, 30);
    for frame in 0..150usize {
        if frame == 14 {
            host.update_entity(&view, |v, vcx| {
                v.workspace_ai_open = true;
                vcx.notify();
            });
        } else if frame == 42 {
            host.update_entity(&view, |v, vcx| {
                v.ask_ai("Q4 营收 同步 Rust", vcx);
                vcx.notify();
            });
        }
        let (_rep, rgba) = host
            .render_offscreen_rgba8()
            .expect("render desktop ai frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_desktop_ai.mp4 ({w}x{h})");
}

fn record_web_tablet(out_dir: &Path) {
    let (w, h, scale) = (1536, 1152, 1.5);
    let (mut host, view) = spawn_host(w, h, scale, None);
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Wiki);
        vcx.notify();
    });

    let mut sink = FfmpegVideoSink::open(&out_dir.join("ui_web_tablet.mp4"), w, h, 30);
    for frame in 0..150usize {
        if frame == 75 {
            host.update_entity(&view, |v, vcx| {
                v.switch_module(NavModule::Drive);
                v.drive_grid_mode = true;
                vcx.notify();
            });
        }
        let (_rep, rgba) = host
            .render_offscreen_rgba8()
            .expect("render web/tablet frame");
        sink.write_frame(&rgba);
    }
    sink.finish();
    println!("Recorded ui_web_tablet.mp4 ({w}x{h})");
}

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/kayshen/Workspace/ZSeven-W/openlark/promo/ui_captures"));
    let filter = std::env::args().nth(2).unwrap_or_default();
    std::fs::create_dir_all(&out_dir).expect("create promo/ui_captures directory");

    if filter.is_empty() || filter == "mobile" {
        record_mobile_doc(&out_dir);
    }
    if filter.is_empty() || filter == "desktop" {
        record_desktop_suite(&out_dir);
    }
    if filter.is_empty() || filter == "duo_f" {
        record_duo_folded(&out_dir);
    }
    if filter.is_empty() || filter == "duo_u" {
        record_duo_unfolded(&out_dir);
    }
    if filter.is_empty() || filter == "ai" {
        record_desktop_ai(&out_dir);
    }
    if filter.is_empty() || filter == "web" {
        record_web_tablet(&out_dir);
    }
}
