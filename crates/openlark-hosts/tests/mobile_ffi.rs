#![cfg(not(target_arch = "wasm32"))]

use std::ffi::CString;

use openlark_hosts::mobile_ffi::*;

#[test]
fn mobile_ffi_lifecycle_resize_pointer_and_render_round_trip() {
    unsafe {
        let handle = openlark_mobile_create(390, 844, 1.0, 47.0, 34.0);
        assert!(!handle.is_null());

        assert_eq!(openlark_mobile_render_frame(handle), 0);
        assert_eq!(openlark_mobile_resize(handle, 820, 1024, 2.0, 24.0, 20.0), 0);
        assert!(openlark_mobile_pointer(handle, 0, 120.0, 60.0) >= 0);
        assert!(openlark_mobile_pointer(handle, 2, 120.0, 60.0) >= 0);

        let mod_slug = CString::new("base").unwrap();
        assert_eq!(openlark_mobile_switch_module(handle, mod_slug.as_ptr()), 0);
        assert_eq!(openlark_mobile_render_frame(handle), 0);

        let doc_slug = CString::new("doc").unwrap();
        assert_eq!(openlark_mobile_switch_module(handle, doc_slug.as_ptr()), 0);
        assert_eq!(openlark_mobile_render_frame(handle), 0);
        assert_eq!(openlark_mobile_wants_text_input(handle), 0);

        let blk_bounds = (*handle)
            .host
            .window()
            .element_bounds(&jian_ui::ElementId::from(("doc-blk-body", 0)))
            .expect("doc block 0 bounds");
        let cx = blk_bounds.origin.x + blk_bounds.size.x * 0.5;
        let cy = blk_bounds.origin.y + blk_bounds.size.y * 0.5;
        assert!(openlark_mobile_pointer(handle, 0, cx, cy) >= 0);
        assert_eq!(openlark_mobile_pointer(handle, 2, cx, cy), 1);
        assert_eq!(openlark_mobile_render_frame(handle), 0);
        assert_eq!(openlark_mobile_wants_text_input(handle), 1);

        let mut rect_before = [0.0f32; 4];
        assert_eq!(
            openlark_mobile_ime_cursor_rect(handle, rect_before.as_mut_ptr()),
            1
        );
        assert!(
            rect_before[0] >= blk_bounds.origin.x - 1.0
                && rect_before[0] <= blk_bounds.origin.x + blk_bounds.size.x + 1.0,
            "caret x {} should sit within block {:?}",
            rect_before[0],
            blk_bounds
        );
        assert!(
            rect_before[1] >= blk_bounds.origin.y - 1.0
                && rect_before[1] <= blk_bounds.origin.y + blk_bounds.size.y + 1.0,
            "caret y {} should sit within block {:?}",
            rect_before[1],
            blk_bounds
        );
        assert!(rect_before[3] >= 12.0, "caret height {}", rect_before[3]);

        let initial_text = (*handle).host.read_entity(&(*handle).view, |v| {
            v.doc_blocks[0].text.clone()
        });
        let c_pre = CString::new("ni hao").unwrap();
        assert_eq!(openlark_mobile_set_preedit(handle, c_pre.as_ptr()), 0);
        assert_eq!((*handle).host.ime_preedit(), Some("ni hao"));
        assert_eq!(openlark_mobile_render_frame(handle), 0);
        let mut rect_pre = [0.0f32; 4];
        assert_eq!(
            openlark_mobile_ime_cursor_rect(handle, rect_pre.as_mut_ptr()),
            1
        );
        assert!(
            rect_pre[2] >= 20.0,
            "preedit cursor span should cover composing pinyin text, got {:?}",
            rect_pre
        );

        let c_text = CString::new("你好!").unwrap();
        assert_eq!(openlark_mobile_text_input(handle, c_text.as_ptr()), 1);
        assert_eq!((*handle).host.ime_preedit(), None);
        assert_eq!(openlark_mobile_render_frame(handle), 0);
        let mut rect_after = [0.0f32; 4];
        assert_eq!(
            openlark_mobile_ime_cursor_rect(handle, rect_after.as_mut_ptr()),
            1
        );
        assert!(
            rect_after[0] > rect_before[0],
            "caret x should advance after text commit: before={} after={}",
            rect_before[0],
            rect_after[0]
        );
        let after_commit = (*handle).host.read_entity(&(*handle).view, |v| {
            v.doc_blocks[0].text.clone()
        });
        assert_eq!(after_commit, format!("{initial_text}你好!"));

        let c_bs = CString::new("backspace").unwrap();
        assert_eq!(openlark_mobile_key_event(handle, c_bs.as_ptr(), 0), 1);
        let after_bs = (*handle).host.read_entity(&(*handle).view, |v| {
            v.doc_blocks[0].text.clone()
        });
        assert_eq!(after_bs, format!("{initial_text}你好"));

        assert_eq!(openlark_mobile_key_event(handle, c_bs.as_ptr(), 8), 1);
        let after_cmd_bs = (*handle).host.read_entity(&(*handle).view, |v| {
            v.doc_blocks[0].text.clone()
        });
        assert!(after_cmd_bs.is_empty());

        openlark_mobile_destroy(handle);
    }
}

#[test]
fn mobile_ffi_detach_surface_null_safety_and_state_preservation() {
    unsafe {
        // Null handle must return -1 safely without panicking.
        assert_eq!(openlark_mobile_detach_surface(std::ptr::null_mut()), -1);

        let handle = openlark_mobile_create(1080, 2340, 3.0, 44.0, 28.0);
        assert!(!handle.is_null());

        // Mutate app state (switch to doc module, edit block text, apply display metrics).
        let doc_slug = CString::new("doc").unwrap();
        assert_eq!(openlark_mobile_switch_module(handle, doc_slug.as_ptr()), 0);
        assert_eq!(openlark_mobile_render_frame(handle), 0);

        let occlusion: [f32; 4] = [140.0, 0.0, 80.0, 36.0];
        let division: [f32; 4] = [0.0, 380.0, 360.0, 12.0];
        assert_eq!(
            openlark_mobile_set_display_metrics(
                handle,
                44.0,
                0.0,
                28.0,
                0.0,
                44.0,
                0.0,
                28.0,
                0.0,
                occlusion.as_ptr(),
                1,
                division.as_ptr(),
                1,
            ),
            0
        );

        let blk_bounds = (*handle)
            .host
            .window()
            .element_bounds(&jian_ui::ElementId::from(("doc-blk-body", 0)))
            .expect("doc block 0 bounds");
        let cx = blk_bounds.origin.x + blk_bounds.size.x * 0.5;
        let cy = blk_bounds.origin.y + blk_bounds.size.y * 0.5;
        assert!(openlark_mobile_pointer(handle, 0, cx, cy) >= 0);
        assert_eq!(openlark_mobile_pointer(handle, 2, cx, cy), 1);
        let marker = CString::new(" [ohos-bg-preserved]").unwrap();
        assert_eq!(openlark_mobile_text_input(handle, marker.as_ptr()), 1);
        let expected_text = (*handle)
            .host
            .read_entity(&(*handle).view, |v| v.doc_blocks[0].text.clone());
        assert!(expected_text.ends_with(" [ohos-bg-preserved]"));

        // Simulate HarmonyOS OnSurfaceDestroyed / background transition (idempotent).
        assert_eq!(openlark_mobile_detach_surface(handle), 0);
        assert!(!(*handle).host.is_surface_attached());
        assert_eq!(openlark_mobile_detach_surface(handle), 0);

        // Rendering falls back cleanly to scene-only without swapchain surface.
        assert_eq!(openlark_mobile_render_frame(handle), 0);

        // Resizing (e.g. foldable unfold while detached) and sync polling continue working.
        assert_eq!(
            openlark_mobile_resize(handle, 2160, 2340, 3.0, 44.0, 28.0),
            0
        );
        assert!(openlark_mobile_poll_sync(handle) >= 0);
        assert_eq!(openlark_mobile_render_frame(handle), 0);

        // Verify null native_window re-attach is safely rejected with -1.
        assert_eq!(
            openlark_mobile_attach_native_window(
                handle,
                std::ptr::null_mut(),
                2160,
                2340,
                3.0,
                1,
            ),
            -1
        );

        // Verify OpenLarkAppView state survived surface detach + resize + poll.
        let preserved_text = (*handle)
            .host
            .read_entity(&(*handle).view, |v| v.doc_blocks[0].text.clone());
        assert_eq!(preserved_text, expected_text);

        openlark_mobile_destroy(handle);
    }
}
