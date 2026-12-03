# OpenLark HarmonyOS NEXT (OpenHarmony API 12+) Host

Native HarmonyOS NEXT application host for OpenLark, rendering the shared pure-Rust `openlark-ui` (`OpenLarkAppView` on `jian-ui` + `wgpu` Vulkan) directly into an ArkUI `XComponent` surface.

## Architecture

```
ArkTS Shell (EntryAbility.ets / Index.ets)
  ├── XComponent (id: openlark_xcomponent, type: SURFACE, libraryname: openlark_ohos)
  ├── Window AvoidArea + Display Foldable Crease Region -> setDisplayMetrics()
  └── @ohos.inputMethod Controller <-> wantsTextInput / getImeCursorRect / setPreedit / setTextInput
            │
            ▼ (NAPI + OH_NativeXComponent)
C++ Native Bridge (entry/src/main/cpp/openlark_ohos_napi.cpp)
  ├── OH_NativeXComponent_Callback (OnSurfaceCreated / Changed / Destroyed / Touch)
  ├── Mouse, Axis/Wheel (ARKUI_UIINPUTEVENT_TYPE_AXIS), and Hardware Key Dispatch
  └── OH_NativeVSync Frame Loop -> openlark_mobile_poll_sync() + openlark_mobile_render_frame()
            │
            ▼ (C ABI — mobile/include/openlark_mobile.h)
Rust Native Library (crates/openlark-hosts -> libopenlark_hosts.so)
  ├── WgpuWindowHost::attach_ohos_surface (RawWindowHandle::OhosNdk + Vulkan)
  ├── openlark_mobile_detach_surface (keeps OpenLarkAppView + CRDT/WS sync alive across background)
  └── Shared openlark-ui + openlark-core (native-http / CRDT sync)
```

## Prerequisites

1. **Rust toolchain** with the HarmonyOS ARM64 target:
   ```bash
   rustup target add aarch64-unknown-linux-ohos
   ```
2. **DevEco Studio / OpenHarmony Native SDK (API 12+)**:
   - Auto-detected at `/Applications/DevEco-Studio.app/Contents/sdk/default/openharmony/native` on macOS, or override via `OHOS_NDK_HOME`.

## Building the Rust Library

Run the cross-compilation and staging script from the repository root (or inside `mobile/ohos`):

```bash
# Release build (default)
./mobile/ohos/build-rust.sh --release

# Or debug build for faster iteration
./mobile/ohos/build-rust.sh --debug
```

This compiles `openlark-hosts` for `aarch64-unknown-linux-ohos` and copies:
- `target/aarch64-unknown-linux-ohos/<profile>/libopenlark_hosts.so` -> `mobile/ohos/entry/libs/arm64-v8a/libopenlark_hosts.so`
- `mobile/include/openlark_mobile.h` -> `mobile/ohos/entry/src/main/cpp/include/openlark_mobile.h`

## Opening in DevEco Studio

1. Run `./mobile/ohos/build-rust.sh` so `entry/libs/arm64-v8a/libopenlark_hosts.so` is staged.
2. Open `mobile/ohos` in DevEco Studio 5.0+.
3. Configure signing in **File -> Project Structure -> Signing Configs** (`default`).
4. Build and run the `entry` HAP on a HarmonyOS NEXT `arm64-v8a` device or emulator.

## Surface Lifecycle & State Preservation

- **`OnSurfaceCreated`**: Lazily creates `OpenLarkMobileHandle` on first launch, attaches the `OHNativeWindow*` with `openlark_mobile_attach_native_window(..., is_ohos=1)`, applies cached safe-area/cutout/foldable metrics and any pending `serverUrl`, and starts `OH_NativeVSync`.
- **`OnSurfaceDestroyed`**: Pauses VSync and calls `openlark_mobile_detach_surface(handle)` so the Vulkan swapchain is released cleanly while `OpenLarkAppView`, document state, and CRDT/WebSocket sync connections stay alive in Rust. When the app returns to foreground, `OnSurfaceCreated` re-attaches the new `OHNativeWindow*` to the existing handle without losing state.
- **`EntryAbility.onDestroy`**: Calls `openlarkOhos.destroy()` -> `openlark_mobile_destroy(handle)` for full teardown.

## Verification Commands

```bash
# Host unit tests (including openlark_mobile_detach_surface null safety & state preservation)
cargo test -p openlark-hosts

# Verify ARM64 ELF binary & exported FFI symbols
file mobile/ohos/entry/libs/arm64-v8a/libopenlark_hosts.so
/Applications/DevEco-Studio.app/Contents/sdk/default/openharmony/native/llvm/bin/llvm-nm \
  -D --defined-only mobile/ohos/entry/libs/arm64-v8a/libopenlark_hosts.so | grep openlark_mobile_
```
