#ifndef JIANGE_MOBILE_H
#define JIANGE_MOBILE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct JiangeMobileHandle JiangeMobileHandle;

JiangeMobileHandle *jiange_mobile_create(
    uint32_t width,
    uint32_t height,
    float dpr,
    float safe_top,
    float safe_bottom);

int32_t jiange_mobile_attach_metal_layer(
    JiangeMobileHandle *handle,
    void *layer,
    uint32_t width,
    uint32_t height,
    float dpr);

int32_t jiange_mobile_attach_native_window(
    JiangeMobileHandle *handle,
    void *native_window,
    uint32_t width,
    uint32_t height,
    float dpr,
    uint32_t is_ohos);

int32_t jiange_mobile_resize(
    JiangeMobileHandle *handle,
    uint32_t width,
    uint32_t height,
    float dpr,
    float safe_top,
    float safe_bottom);

int32_t jiange_mobile_set_display_metrics(
    JiangeMobileHandle *handle,
    float safe_top,
    float safe_right,
    float safe_bottom,
    float safe_left,
    float corner_top,
    float corner_right,
    float corner_bottom,
    float corner_left,
    const float *occlusion_xywh,
    uint32_t occlusion_count,
    const float *division_xywh,
    uint32_t division_count);

int32_t jiange_mobile_pointer(
    JiangeMobileHandle *handle,
    uint32_t phase,
    float x,
    float y);

int32_t jiange_mobile_scroll(
    JiangeMobileHandle *handle,
    float x,
    float y,
    float dx,
    float dy);

int32_t jiange_mobile_key(JiangeMobileHandle *handle, const char *key_utf8);

int32_t jiange_mobile_text_input(JiangeMobileHandle *handle, const char *text_utf8);

int32_t jiange_mobile_key_event(
    JiangeMobileHandle *handle,
    const char *key_utf8,
    uint32_t modifiers_mask);

int32_t jiange_mobile_wants_text_input(JiangeMobileHandle *handle);

int32_t jiange_mobile_ime_cursor_rect(JiangeMobileHandle *handle, float *out_xywh);

int32_t jiange_mobile_set_preedit(JiangeMobileHandle *handle, const char *text_utf8);

int32_t jiange_mobile_switch_module(JiangeMobileHandle *handle, const char *slug_utf8);

int32_t jiange_mobile_connect_server(JiangeMobileHandle *handle, const char *url_utf8);

int32_t jiange_mobile_poll_sync(JiangeMobileHandle *handle);

int32_t jiange_mobile_render_frame(JiangeMobileHandle *handle);

void jiange_mobile_destroy(JiangeMobileHandle *handle);

#ifdef __cplusplus
}
#endif

#endif
