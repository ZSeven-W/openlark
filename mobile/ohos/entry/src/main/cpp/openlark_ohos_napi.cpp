#include <ace/xcomponent/native_interface_xcomponent.h>
#include <ace/xcomponent/native_xcomponent_key_event.h>
#include <arkui/ui_input_event.h>
#include <hilog/log.h>
#include <napi/native_api.h>
#include <native_vsync/native_vsync.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

#include "openlark_mobile.h"

#undef LOG_DOMAIN
#undef LOG_TAG
#define LOG_DOMAIN 0x004C
#define LOG_TAG "OpenLarkOHOS"

namespace {

constexpr uint32_t MOD_SHIFT = 1u << 0;
constexpr uint32_t MOD_CTRL = 1u << 1;
constexpr uint32_t MOD_ALT = 1u << 2;
constexpr uint32_t MOD_META = 1u << 3;

struct OpenLarkBridgeState {
    std::mutex mu;
    OpenLarkMobileHandle *handle = nullptr;
    OH_NativeXComponent *xcomponent = nullptr;
    OH_NativeVSync *vsync = nullptr;

    bool surfaceAttached = false;
    bool vsyncRunning = false;
    bool mouseLeftDown = false;

    uint32_t width = 1080;
    uint32_t height = 2340;
    float dpr = 3.0f;

    float safeTop = 0.0f;
    float safeRight = 0.0f;
    float safeBottom = 0.0f;
    float safeLeft = 0.0f;

    float cornerTop = 0.0f;
    float cornerRight = 0.0f;
    float cornerBottom = 0.0f;
    float cornerLeft = 0.0f;

    std::vector<float> occlusions;
    std::vector<float> divisions;

    std::string serverUrl;
    bool serverConnectPending = false;
    uint32_t modifierMask = 0;
};

OpenLarkBridgeState g_state;

static void OnVSyncFrame(long long /*timestamp*/, void * /*data*/);

static float SafeDprLocked() {
    return (std::isfinite(g_state.dpr) && g_state.dpr >= 0.25f) ? g_state.dpr : 1.0f;
}

static void ApplyDisplayMetricsLocked() {
    if (g_state.handle == nullptr) {
        return;
    }
    const uint32_t occCount = static_cast<uint32_t>(g_state.occlusions.size() / 4);
    const uint32_t divCount = static_cast<uint32_t>(g_state.divisions.size() / 4);
    openlark_mobile_set_display_metrics(
        g_state.handle,
        g_state.safeTop,
        g_state.safeRight,
        g_state.safeBottom,
        g_state.safeLeft,
        g_state.cornerTop,
        g_state.cornerRight,
        g_state.cornerBottom,
        g_state.cornerLeft,
        occCount > 0 ? g_state.occlusions.data() : nullptr,
        occCount,
        divCount > 0 ? g_state.divisions.data() : nullptr,
        divCount);
}

static void SyncSoftKeyboardFlagLocked() {
    if (g_state.xcomponent != nullptr && g_state.handle != nullptr) {
        const bool wants = openlark_mobile_wants_text_input(g_state.handle) == 1;
        OH_NativeXComponent_SetNeedSoftKeyboard(g_state.xcomponent, wants);
    }
}

static void StartVSyncLocked() {
    if (g_state.vsync == nullptr) {
        static constexpr const char kVsyncName[] = "OpenLarkVSync";
        g_state.vsync = OH_NativeVSync_Create(
            kVsyncName, static_cast<unsigned int>(std::strlen(kVsyncName)));
        if (g_state.vsync == nullptr) {
            OH_LOG_ERROR(LOG_APP, "OH_NativeVSync_Create failed");
            return;
        }
    }
    if (!g_state.vsyncRunning) {
        g_state.vsyncRunning = true;
        int rc = OH_NativeVSync_RequestFrame(g_state.vsync, OnVSyncFrame, nullptr);
        if (rc != 0) {
            OH_LOG_WARN(LOG_APP, "OH_NativeVSync_RequestFrame failed: %{public}d", rc);
            g_state.vsyncRunning = false;
        }
    }
}

static void OnVSyncFrame(long long /*timestamp*/, void * /*data*/) {
    std::lock_guard<std::mutex> lock(g_state.mu);
    if (!g_state.vsyncRunning || !g_state.surfaceAttached || g_state.handle == nullptr) {
        return;
    }

    openlark_mobile_poll_sync(g_state.handle);
    openlark_mobile_render_frame(g_state.handle);

    if (g_state.vsync != nullptr && g_state.vsyncRunning) {
        int rc = OH_NativeVSync_RequestFrame(g_state.vsync, OnVSyncFrame, nullptr);
        if (rc != 0) {
            OH_LOG_WARN(LOG_APP, "OH_NativeVSync_RequestFrame reschedule failed: %{public}d", rc);
            g_state.vsyncRunning = false;
        }
    }
}

// --- OH_NativeXComponent Lifecycle & Touch Callbacks ---

static void OnSurfaceCreatedCB(OH_NativeXComponent *component, void *window) {
    if (component == nullptr || window == nullptr) {
        OH_LOG_ERROR(LOG_APP, "OnSurfaceCreatedCB received null component or window");
        return;
    }

    uint64_t width = 0;
    uint64_t height = 0;
    int32_t sizeRet = OH_NativeXComponent_GetXComponentSize(component, window, &width, &height);
    if (sizeRet != OH_NATIVEXCOMPONENT_RESULT_SUCCESS || width == 0 || height == 0) {
        width = 1080;
        height = 2340;
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.xcomponent = component;
    g_state.width = static_cast<uint32_t>(std::max<uint64_t>(1, width));
    g_state.height = static_cast<uint32_t>(std::max<uint64_t>(1, height));
    const float dpr = SafeDprLocked();

    if (g_state.handle == nullptr) {
        g_state.handle = openlark_mobile_create(
            g_state.width, g_state.height, dpr, g_state.safeTop, g_state.safeBottom);
        if (g_state.handle == nullptr) {
            OH_LOG_ERROR(LOG_APP, "openlark_mobile_create failed");
            return;
        }
    }

    int32_t attachRc = openlark_mobile_attach_native_window(
        g_state.handle, window, g_state.width, g_state.height, dpr, 1 /* is_ohos */);
    if (attachRc != 0) {
        OH_LOG_ERROR(LOG_APP, "openlark_mobile_attach_native_window(is_ohos=1) failed: %{public}d",
                     attachRc);
        g_state.surfaceAttached = false;
    } else {
        g_state.surfaceAttached = true;
    }

    ApplyDisplayMetricsLocked();
    openlark_mobile_resize(
        g_state.handle, g_state.width, g_state.height, dpr, g_state.safeTop, g_state.safeBottom);

    if (g_state.serverConnectPending && !g_state.serverUrl.empty()) {
        int32_t connRc = openlark_mobile_connect_server(g_state.handle, g_state.serverUrl.c_str());
        OH_LOG_INFO(LOG_APP, "Deferred connectServer rc=%{public}d", connRc);
        g_state.serverConnectPending = false;
    }

    openlark_mobile_render_frame(g_state.handle);
    StartVSyncLocked();
    OH_LOG_INFO(LOG_APP, "OnSurfaceCreated: %{public}ux%{public}u dpr=%.2f attached=%{public}d",
                g_state.width, g_state.height, dpr, g_state.surfaceAttached ? 1 : 0);
}

static void OnSurfaceChangedCB(OH_NativeXComponent *component, void *window) {
    if (component == nullptr || window == nullptr) {
        return;
    }

    uint64_t width = 0;
    uint64_t height = 0;
    if (OH_NativeXComponent_GetXComponentSize(component, window, &width, &height) !=
            OH_NATIVEXCOMPONENT_RESULT_SUCCESS ||
        width == 0 || height == 0) {
        return;
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.width = static_cast<uint32_t>(std::max<uint64_t>(1, width));
    g_state.height = static_cast<uint32_t>(std::max<uint64_t>(1, height));
    if (g_state.handle == nullptr) {
        return;
    }

    const float dpr = SafeDprLocked();
    openlark_mobile_resize(
        g_state.handle, g_state.width, g_state.height, dpr, g_state.safeTop, g_state.safeBottom);
    ApplyDisplayMetricsLocked();
    openlark_mobile_render_frame(g_state.handle);
}

static void OnSurfaceDestroyedCB(OH_NativeXComponent * /*component*/, void * /*window*/) {
    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.vsyncRunning = false;
    g_state.surfaceAttached = false;
    g_state.mouseLeftDown = false;
    if (g_state.handle != nullptr) {
        // Release the GPU swapchain surface cleanly while keeping OpenLarkAppView,
        // CRDT/WebSocket sync state, and WgpuWindowHost alive for fast resume.
        int32_t rc = openlark_mobile_detach_surface(g_state.handle);
        OH_LOG_INFO(LOG_APP, "OnSurfaceDestroyed: detached surface rc=%{public}d", rc);
    }
}

static void DispatchTouchEventCB(OH_NativeXComponent *component, void *window) {
    if (component == nullptr || window == nullptr) {
        return;
    }

    OH_NativeXComponent_TouchEvent touchEvent{};
    if (OH_NativeXComponent_GetTouchEvent(component, window, &touchEvent) !=
        OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        return;
    }

    uint32_t phase = 3;
    switch (touchEvent.type) {
        case OH_NATIVEXCOMPONENT_DOWN:
            phase = 0;
            break;
        case OH_NATIVEXCOMPONENT_MOVE:
            phase = 1;
            break;
        case OH_NATIVEXCOMPONENT_UP:
            phase = 2;
            break;
        case OH_NATIVEXCOMPONENT_CANCEL:
        default:
            phase = 3;
            break;
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return;
    }

    const float dpr = SafeDprLocked();
    const float lx = touchEvent.x / dpr;
    const float ly = touchEvent.y / dpr;
    openlark_mobile_pointer(g_state.handle, phase, lx, ly);
    if (phase == 2) {
        openlark_mobile_render_frame(g_state.handle);
        SyncSoftKeyboardFlagLocked();
    }
}

// --- Mouse, Wheel/Axis, and Hardware Key Callbacks ---

static void DispatchMouseEventCB(OH_NativeXComponent *component, void *window) {
    if (component == nullptr || window == nullptr) {
        return;
    }

    OH_NativeXComponent_MouseEvent mouseEvent{};
    if (OH_NativeXComponent_GetMouseEvent(component, window, &mouseEvent) !=
        OH_NATIVEXCOMPONENT_RESULT_SUCCESS) {
        return;
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return;
    }

    const float dpr = SafeDprLocked();
    const float lx = mouseEvent.x / dpr;
    const float ly = mouseEvent.y / dpr;

    switch (mouseEvent.action) {
        case OH_NATIVEXCOMPONENT_MOUSE_PRESS:
            if (mouseEvent.button == OH_NATIVEXCOMPONENT_LEFT_BUTTON) {
                g_state.mouseLeftDown = true;
                openlark_mobile_pointer(g_state.handle, 0, lx, ly);
                openlark_mobile_render_frame(g_state.handle);
            }
            break;
        case OH_NATIVEXCOMPONENT_MOUSE_MOVE:
            if (g_state.mouseLeftDown) {
                openlark_mobile_pointer(g_state.handle, 1, lx, ly);
            }
            break;
        case OH_NATIVEXCOMPONENT_MOUSE_RELEASE:
            if (g_state.mouseLeftDown || mouseEvent.button == OH_NATIVEXCOMPONENT_LEFT_BUTTON) {
                g_state.mouseLeftDown = false;
                openlark_mobile_pointer(g_state.handle, 2, lx, ly);
                openlark_mobile_render_frame(g_state.handle);
                SyncSoftKeyboardFlagLocked();
            }
            break;
        case OH_NATIVEXCOMPONENT_MOUSE_CANCEL:
            if (g_state.mouseLeftDown) {
                g_state.mouseLeftDown = false;
                openlark_mobile_pointer(g_state.handle, 3, lx, ly);
            }
            break;
        default:
            break;
    }
}

static void DispatchHoverEventCB(OH_NativeXComponent * /*component*/, bool /*isHover*/) {}

static void OnAxisEventCB(OH_NativeXComponent * /*component*/,
                          ArkUI_UIInputEvent *event,
                          ArkUI_UIInputEvent_Type type) {
    if (event == nullptr || type != ARKUI_UIINPUTEVENT_TYPE_AXIS) {
        return;
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return;
    }

    const float dpr = SafeDprLocked();
    const float lx = OH_ArkUI_PointerEvent_GetX(event) / dpr;
    const float ly = OH_ArkUI_PointerEvent_GetY(event) / dpr;
    const float dx = static_cast<float>(OH_ArkUI_AxisEvent_GetHorizontalAxisValue(event));
    const float dy = static_cast<float>(OH_ArkUI_AxisEvent_GetVerticalAxisValue(event));

    if (std::fabs(dx) > 0.001f || std::fabs(dy) > 0.001f) {
        openlark_mobile_scroll(g_state.handle, lx, ly, dx, dy);
        openlark_mobile_render_frame(g_state.handle);
    }
}

static bool MapKeyCodeToName(OH_NativeXComponent_KeyCode code,
                             bool shiftDown,
                             std::string &outKey,
                             std::string &outPrintable) {
    outKey.clear();
    outPrintable.clear();

    if (code >= KEY_A && code <= KEY_Z) {
        const char base = static_cast<char>('a' + (code - KEY_A));
        outKey.assign(1, base);
        outPrintable.assign(1, shiftDown ? static_cast<char>('A' + (code - KEY_A)) : base);
        return true;
    }
    if (code >= KEY_0 && code <= KEY_9) {
        static constexpr const char *kShiftedDigits = ")!@#$%^&*(";
        const int idx = code - KEY_0;
        outKey.assign(1, static_cast<char>('0' + idx));
        outPrintable.assign(1, shiftDown ? kShiftedDigits[idx] : static_cast<char>('0' + idx));
        return true;
    }

    switch (code) {
        case KEY_ENTER:
            outKey = "enter";
            return true;
        case KEY_DEL:
            outKey = "backspace";
            return true;
        case KEY_FORWARD_DEL:
            outKey = "delete";
            return true;
        case KEY_TAB:
            outKey = "tab";
            return true;
        case KEY_ESCAPE:
            outKey = "escape";
            return true;
        case KEY_SPACE:
            outKey = " ";
            outPrintable = " ";
            return true;
        case KEY_DPAD_LEFT:
            outKey = "arrowleft";
            return true;
        case KEY_DPAD_RIGHT:
            outKey = "arrowright";
            return true;
        case KEY_DPAD_UP:
            outKey = "arrowup";
            return true;
        case KEY_DPAD_DOWN:
            outKey = "arrowdown";
            return true;
        case KEY_MOVE_HOME:
            outKey = "home";
            return true;
        case KEY_MOVE_END:
            outKey = "end";
            return true;
        case KEY_PAGE_UP:
            outKey = "pageup";
            return true;
        case KEY_PAGE_DOWN:
            outKey = "pagedown";
            return true;
        case KEY_MINUS:
            outKey = "-";
            outPrintable = shiftDown ? "_" : "-";
            return true;
        case KEY_EQUALS:
            outKey = "=";
            outPrintable = shiftDown ? "+" : "=";
            return true;
        case KEY_LEFT_BRACKET:
            outKey = "[";
            outPrintable = shiftDown ? "{" : "[";
            return true;
        case KEY_RIGHT_BRACKET:
            outKey = "]";
            outPrintable = shiftDown ? "}" : "]";
            return true;
        case KEY_BACKSLASH:
            outKey = "\\";
            outPrintable = shiftDown ? "|" : "\\";
            return true;
        case KEY_SEMICOLON:
            outKey = ";";
            outPrintable = shiftDown ? ":" : ";";
            return true;
        case KEY_APOSTROPHE:
            outKey = "'";
            outPrintable = shiftDown ? "\"" : "'";
            return true;
        case KEY_COMMA:
            outKey = ",";
            outPrintable = shiftDown ? "<" : ",";
            return true;
        case KEY_PERIOD:
            outKey = ".";
            outPrintable = shiftDown ? ">" : ".";
            return true;
        case KEY_SLASH:
            outKey = "/";
            outPrintable = shiftDown ? "?" : "/";
            return true;
        case KEY_GRAVE:
            outKey = "`";
            outPrintable = shiftDown ? "~" : "`";
            return true;
        default:
            return false;
    }
}

static void OnKeyEventCB(OH_NativeXComponent *component, void * /*window*/) {
    if (component == nullptr) {
        return;
    }

    OH_NativeXComponent_KeyEvent *keyEvent = nullptr;
    if (OH_NativeXComponent_GetKeyEvent(component, &keyEvent) !=
            OH_NATIVEXCOMPONENT_RESULT_SUCCESS ||
        keyEvent == nullptr) {
        return;
    }

    OH_NativeXComponent_KeyAction action = OH_NATIVEXCOMPONENT_KEY_ACTION_UNKNOWN;
    OH_NativeXComponent_KeyCode code = KEY_UNKNOWN;
    OH_NativeXComponent_GetKeyEventAction(keyEvent, &action);
    OH_NativeXComponent_GetKeyEventCode(keyEvent, &code);

    std::lock_guard<std::mutex> lock(g_state.mu);
    const bool isDown = (action == OH_NATIVEXCOMPONENT_KEY_ACTION_DOWN);
    const bool isUp = (action == OH_NATIVEXCOMPONENT_KEY_ACTION_UP);

    auto updateMod = [&](uint32_t bit) {
        if (isDown) {
            g_state.modifierMask |= bit;
        } else if (isUp) {
            g_state.modifierMask &= ~bit;
        }
    };

    switch (code) {
        case KEY_SHIFT_LEFT:
        case KEY_SHIFT_RIGHT:
            updateMod(MOD_SHIFT);
            return;
        case KEY_CTRL_LEFT:
        case KEY_CTRL_RIGHT:
            updateMod(MOD_CTRL);
            return;
        case KEY_ALT_LEFT:
        case KEY_ALT_RIGHT:
            updateMod(MOD_ALT);
            return;
        case KEY_META_LEFT:
        case KEY_META_RIGHT:
            updateMod(MOD_META);
            return;
        default:
            break;
    }

    if (!isDown || g_state.handle == nullptr) {
        return;
    }

    std::string keyName;
    std::string printable;
    if (!MapKeyCodeToName(code, (g_state.modifierMask & MOD_SHIFT) != 0, keyName, printable)) {
        return;
    }

    const bool hasShortcutMod = (g_state.modifierMask & (MOD_CTRL | MOD_ALT | MOD_META)) != 0;
    if (!hasShortcutMod && !printable.empty() &&
        openlark_mobile_wants_text_input(g_state.handle) == 1) {
        openlark_mobile_text_input(g_state.handle, printable.c_str());
    } else {
        openlark_mobile_key_event(g_state.handle, keyName.c_str(), g_state.modifierMask);
    }
    openlark_mobile_render_frame(g_state.handle);
    SyncSoftKeyboardFlagLocked();
}

static OH_NativeXComponent_Callback g_xcomponentCallback = {
    .OnSurfaceCreated = OnSurfaceCreatedCB,
    .OnSurfaceChanged = OnSurfaceChangedCB,
    .OnSurfaceDestroyed = OnSurfaceDestroyedCB,
    .DispatchTouchEvent = DispatchTouchEventCB,
};

static OH_NativeXComponent_MouseEvent_Callback g_mouseCallback = {
    .DispatchMouseEvent = DispatchMouseEventCB,
    .DispatchHoverEvent = DispatchHoverEventCB,
};

// --- NAPI Argument Helpers ---

static bool GetNapiString(napi_env env, napi_value val, std::string &out) {
    size_t len = 0;
    if (napi_get_value_string_utf8(env, val, nullptr, 0, &len) != napi_ok) {
        return false;
    }
    out.resize(len);
    if (len == 0) {
        return true;
    }
    size_t copied = 0;
    return napi_get_value_string_utf8(env, val, out.data(), len + 1, &copied) == napi_ok;
}

static float GetNapiFloat(napi_env env, napi_value val, float fallback = 0.0f) {
    double d = 0.0;
    if (napi_get_value_double(env, val, &d) != napi_ok || !std::isfinite(d)) {
        return fallback;
    }
    return static_cast<float>(d);
}

static void ReadNapiFloatArray(napi_env env, napi_value val, std::vector<float> &out) {
    out.clear();
    bool isArray = false;
    if (napi_is_array(env, val, &isArray) != napi_ok || !isArray) {
        return;
    }
    uint32_t len = 0;
    if (napi_get_array_length(env, val, &len) != napi_ok) {
        return;
    }
    // Cap at 32 rects (128 floats) matching Rust mobile_ffi.rs bounds.
    const uint32_t capped = std::min<uint32_t>(len, 128);
    out.reserve(capped);
    for (uint32_t i = 0; i < capped; ++i) {
        napi_value elem = nullptr;
        if (napi_get_element(env, val, i, &elem) == napi_ok) {
            out.push_back(GetNapiFloat(env, elem, 0.0f));
        }
    }
}

static napi_value MakeInt32(napi_env env, int32_t value) {
    napi_value result = nullptr;
    napi_create_int32(env, value, &result);
    return result;
}

static napi_value MakeBool(napi_env env, bool value) {
    napi_value result = nullptr;
    napi_get_boolean(env, value, &result);
    return result;
}

static napi_value MakeUndefined(napi_env env) {
    napi_value result = nullptr;
    napi_get_undefined(env, &result);
    return result;
}

// --- NAPI Exports for ArkTS ---

// setDisplayMetrics(dpr, safeTop, safeRight, safeBottom, safeLeft,
//                   cornerTop, cornerRight, cornerBottom, cornerLeft,
//                   occlusions: number[], divisions: number[]): number
static napi_value NapiSetDisplayMetrics(napi_env env, napi_callback_info info) {
    size_t argc = 11;
    napi_value args[11]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 5) {
        return MakeInt32(env, -1);
    }

    const float dpr = std::max(0.25f, GetNapiFloat(env, args[0], 1.0f));
    const float safeTop = GetNapiFloat(env, args[1], 0.0f);
    const float safeRight = GetNapiFloat(env, args[2], 0.0f);
    const float safeBottom = GetNapiFloat(env, args[3], 0.0f);
    const float safeLeft = GetNapiFloat(env, args[4], 0.0f);
    const float cornerTop = argc > 5 ? GetNapiFloat(env, args[5], safeTop) : safeTop;
    const float cornerRight = argc > 6 ? GetNapiFloat(env, args[6], safeRight) : safeRight;
    const float cornerBottom = argc > 7 ? GetNapiFloat(env, args[7], safeBottom) : safeBottom;
    const float cornerLeft = argc > 8 ? GetNapiFloat(env, args[8], safeLeft) : safeLeft;

    std::vector<float> occ;
    std::vector<float> div;
    if (argc > 9) {
        ReadNapiFloatArray(env, args[9], occ);
    }
    if (argc > 10) {
        ReadNapiFloatArray(env, args[10], div);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    const bool dprChanged = std::fabs(g_state.dpr - dpr) > 0.001f;
    g_state.dpr = dpr;
    g_state.safeTop = safeTop;
    g_state.safeRight = safeRight;
    g_state.safeBottom = safeBottom;
    g_state.safeLeft = safeLeft;
    g_state.cornerTop = cornerTop;
    g_state.cornerRight = cornerRight;
    g_state.cornerBottom = cornerBottom;
    g_state.cornerLeft = cornerLeft;
    g_state.occlusions = std::move(occ);
    g_state.divisions = std::move(div);

    if (g_state.handle != nullptr) {
        if (dprChanged) {
            openlark_mobile_resize(
                g_state.handle, g_state.width, g_state.height, dpr, safeTop, safeBottom);
        }
        ApplyDisplayMetricsLocked();
        openlark_mobile_render_frame(g_state.handle);
    }
    return MakeInt32(env, 0);
}

static napi_value NapiSetTextInput(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeInt32(env, -1);
    }
    std::string text;
    if (!GetNapiString(env, args[0], text)) {
        return MakeInt32(env, -1);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return MakeInt32(env, -1);
    }
    int32_t rc = openlark_mobile_text_input(g_state.handle, text.c_str());
    openlark_mobile_render_frame(g_state.handle);
    return MakeInt32(env, rc);
}

static napi_value NapiSetPreedit(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeInt32(env, -1);
    }
    std::string text;
    if (!GetNapiString(env, args[0], text)) {
        return MakeInt32(env, -1);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return MakeInt32(env, -1);
    }
    int32_t rc = openlark_mobile_set_preedit(g_state.handle, text.c_str());
    openlark_mobile_render_frame(g_state.handle);
    return MakeInt32(env, rc);
}

static napi_value NapiSendKeyEvent(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeInt32(env, -1);
    }
    std::string key;
    if (!GetNapiString(env, args[0], key)) {
        return MakeInt32(env, -1);
    }
    uint32_t mods = 0;
    if (argc >= 2) {
        napi_get_value_uint32(env, args[1], &mods);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return MakeInt32(env, -1);
    }
    int32_t rc = openlark_mobile_key_event(g_state.handle, key.c_str(), mods);
    openlark_mobile_render_frame(g_state.handle);
    SyncSoftKeyboardFlagLocked();
    return MakeInt32(env, rc);
}

static napi_value NapiWantsTextInput(napi_env env, napi_callback_info /*info*/) {
    std::lock_guard<std::mutex> lock(g_state.mu);
    const bool wants =
        (g_state.handle != nullptr) && (openlark_mobile_wants_text_input(g_state.handle) == 1);
    return MakeBool(env, wants);
}

static napi_value NapiGetImeCursorRect(napi_env env, napi_callback_info /*info*/) {
    float rect[4] = {0.0f, 0.0f, 0.0f, 0.0f};
    int32_t rc = 0;
    {
        std::lock_guard<std::mutex> lock(g_state.mu);
        if (g_state.handle != nullptr) {
            rc = openlark_mobile_ime_cursor_rect(g_state.handle, rect);
        }
    }
    if (rc != 1) {
        napi_value nullVal = nullptr;
        napi_get_null(env, &nullVal);
        return nullVal;
    }

    napi_value arr = nullptr;
    napi_create_array_with_length(env, 4, &arr);
    for (uint32_t i = 0; i < 4; ++i) {
        napi_value v = nullptr;
        napi_create_double(env, static_cast<double>(rect[i]), &v);
        napi_set_element(env, arr, i, v);
    }
    return arr;
}

static napi_value NapiConnectServer(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeInt32(env, -1);
    }
    std::string url;
    if (!GetNapiString(env, args[0], url)) {
        return MakeInt32(env, -1);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.serverUrl = url;
    if (g_state.handle == nullptr) {
        g_state.serverConnectPending = !url.empty();
        return MakeInt32(env, 0);
    }
    g_state.serverConnectPending = false;
    int32_t rc = openlark_mobile_connect_server(g_state.handle, url.c_str());
    openlark_mobile_render_frame(g_state.handle);
    return MakeInt32(env, rc);
}

static napi_value NapiSetServerUrl(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeUndefined(env);
    }
    std::string url;
    if (!GetNapiString(env, args[0], url)) {
        return MakeUndefined(env);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.serverUrl = url;
    if (g_state.handle != nullptr && !url.empty()) {
        g_state.serverConnectPending = false;
        openlark_mobile_connect_server(g_state.handle, url.c_str());
        openlark_mobile_render_frame(g_state.handle);
    } else {
        g_state.serverConnectPending = !url.empty();
    }
    return MakeUndefined(env);
}

static napi_value NapiSwitchModule(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1]{};
    if (napi_get_cb_info(env, info, &argc, args, nullptr, nullptr) != napi_ok || argc < 1) {
        return MakeInt32(env, -1);
    }
    std::string slug;
    if (!GetNapiString(env, args[0], slug)) {
        return MakeInt32(env, -1);
    }

    std::lock_guard<std::mutex> lock(g_state.mu);
    if (g_state.handle == nullptr) {
        return MakeInt32(env, -1);
    }
    int32_t rc = openlark_mobile_switch_module(g_state.handle, slug.c_str());
    openlark_mobile_render_frame(g_state.handle);
    return MakeInt32(env, rc);
}

static napi_value NapiDestroy(napi_env env, napi_callback_info /*info*/) {
    std::lock_guard<std::mutex> lock(g_state.mu);
    g_state.vsyncRunning = false;
    g_state.surfaceAttached = false;
    g_state.mouseLeftDown = false;
    if (g_state.vsync != nullptr) {
        OH_NativeVSync_Destroy(g_state.vsync);
        g_state.vsync = nullptr;
    }
    if (g_state.handle != nullptr) {
        openlark_mobile_destroy(g_state.handle);
        g_state.handle = nullptr;
    }
    g_state.xcomponent = nullptr;
    return MakeUndefined(env);
}

static napi_value Init(napi_env env, napi_value exports) {
    if (env == nullptr || exports == nullptr) {
        return exports;
    }

    // Bind OH_NativeXComponent callbacks when loaded by ArkUI XComponent(libraryname: 'openlark_ohos').
    napi_value exportInstance = nullptr;
    if (napi_get_named_property(env, exports, OH_NATIVE_XCOMPONENT_OBJ, &exportInstance) ==
            napi_ok &&
        exportInstance != nullptr) {
        OH_NativeXComponent *nativeXComponent = nullptr;
        if (napi_unwrap(env, exportInstance, reinterpret_cast<void **>(&nativeXComponent)) ==
                napi_ok &&
            nativeXComponent != nullptr) {
            OH_NativeXComponent_RegisterCallback(nativeXComponent, &g_xcomponentCallback);
            OH_NativeXComponent_RegisterMouseEventCallback(nativeXComponent, &g_mouseCallback);
            OH_NativeXComponent_RegisterKeyEventCallback(nativeXComponent, OnKeyEventCB);
            OH_NativeXComponent_RegisterUIInputEventCallback(
                nativeXComponent, OnAxisEventCB, ARKUI_UIINPUTEVENT_TYPE_AXIS);
            OH_LOG_INFO(LOG_APP, "Registered OH_NativeXComponent callbacks");
        }
    }

    napi_property_descriptor desc[] = {
        {"setDisplayMetrics", nullptr, NapiSetDisplayMetrics, nullptr, nullptr, nullptr,
         napi_default, nullptr},
        {"setTextInput", nullptr, NapiSetTextInput, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"setPreedit", nullptr, NapiSetPreedit, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"sendKeyEvent", nullptr, NapiSendKeyEvent, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"wantsTextInput", nullptr, NapiWantsTextInput, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"getImeCursorRect", nullptr, NapiGetImeCursorRect, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"connectServer", nullptr, NapiConnectServer, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"switchModule", nullptr, NapiSwitchModule, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"setServerUrl", nullptr, NapiSetServerUrl, nullptr, nullptr, nullptr, napi_default,
         nullptr},
        {"destroy", nullptr, NapiDestroy, nullptr, nullptr, nullptr, napi_default, nullptr},
    };
    napi_define_properties(env, exports, sizeof(desc) / sizeof(desc[0]), desc);
    return exports;
}

static napi_module g_openlarkModule = {
    .nm_version = 1,
    .nm_flags = 0,
    .nm_filename = nullptr,
    .nm_register_func = Init,
    .nm_modname = "openlark_ohos",
    .nm_priv = nullptr,
    .reserved = {nullptr},
};

}  // namespace

extern "C" __attribute__((constructor)) void RegisterOpenLarkOhosModule(void) {
    napi_module_register(&g_openlarkModule);
}
