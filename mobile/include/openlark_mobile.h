#ifndef OPENLARK_MOBILE_H
#define OPENLARK_MOBILE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct OpenLarkMobileHandle OpenLarkMobileHandle;

OpenLarkMobileHandle *openlark_mobile_create(
    uint32_t width,
    uint32_t height,
    float dpr,
    float safe_top,
    float safe_bottom);

int32_t openlark_mobile_attach_metal_layer(
    OpenLarkMobileHandle *handle,
    void *layer,
    uint32_t width,
    uint32_t height,
    float dpr);

int32_t openlark_mobile_attach_native_window(
    OpenLarkMobileHandle *handle,
    void *native_window,
    uint32_t width,
    uint32_t height,
    float dpr,
    uint32_t is_ohos);

int32_t openlark_mobile_detach_surface(OpenLarkMobileHandle *handle);

int32_t openlark_mobile_resize(
    OpenLarkMobileHandle *handle,
    uint32_t width,
    uint32_t height,
    float dpr,
    float safe_top,
    float safe_bottom);

int32_t openlark_mobile_set_display_metrics(
    OpenLarkMobileHandle *handle,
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

int32_t openlark_mobile_pointer(
    OpenLarkMobileHandle *handle,
    uint32_t phase,
    float x,
    float y);

int32_t openlark_mobile_scroll(
    OpenLarkMobileHandle *handle,
    float x,
    float y,
    float dx,
    float dy);

int32_t openlark_mobile_key(OpenLarkMobileHandle *handle, const char *key_utf8);

int32_t openlark_mobile_text_input(OpenLarkMobileHandle *handle, const char *text_utf8);

int32_t openlark_mobile_key_event(
    OpenLarkMobileHandle *handle,
    const char *key_utf8,
    uint32_t modifiers_mask);

int32_t openlark_mobile_wants_text_input(OpenLarkMobileHandle *handle);

int32_t openlark_mobile_ime_cursor_rect(OpenLarkMobileHandle *handle, float *out_xywh);

int32_t openlark_mobile_set_preedit(OpenLarkMobileHandle *handle, const char *text_utf8);

int32_t openlark_mobile_switch_module(OpenLarkMobileHandle *handle, const char *slug_utf8);

int32_t openlark_mobile_connect_server(OpenLarkMobileHandle *handle, const char *url_utf8);

int32_t openlark_mobile_poll_sync(OpenLarkMobileHandle *handle);

int32_t openlark_mobile_render_frame(OpenLarkMobileHandle *handle);

void openlark_mobile_destroy(OpenLarkMobileHandle *handle);

#ifdef __cplusplus
}
#endif

#endif
