/**
 * Update DPR, 4-edge safe-area insets (vp), corner safe-area insets (vp),
 * display cutout/occlusion rects ([x, y, w, h, ...] in vp), and foldable
 * crease/division rects ([x, y, w, h, ...] in vp).
 */
export const setDisplayMetrics: (
  dpr: number,
  safeTop: number,
  safeRight: number,
  safeBottom: number,
  safeLeft: number,
  cornerTop: number,
  cornerRight: number,
  cornerBottom: number,
  cornerLeft: number,
  occlusions: number[],
  divisions: number[],
) => number;

/** Commit UTF-8 text from the HarmonyOS soft keyboard / IME. */
export const setTextInput: (text: string) => number;

/** Update inline IME composition / preedit string (empty string clears). */
export const setPreedit: (text: string) => number;

/** Dispatch a key event with optional modifier mask (1=Shift, 2=Ctrl, 4=Alt, 8=Meta). */
export const sendKeyEvent: (key: string, modifiersMask?: number) => number;

/** Returns true when the active OpenLark element expects text input. */
export const wantsTextInput: () => boolean;

/** Returns [x, y, width, height] (in logical vp) of the active IME caret, or null. */
export const getImeCursorRect: () => number[] | null;

/** Connect immediately to an openlark-server base URL (e.g. http://192.168.1.10:8080). */
export const connectServer: (url: string) => number;

/** Switch the active OpenLark navigation module (e.g. "doc", "sheet", "base", "slides"). */
export const switchModule: (slug: string) => number;

/** Configure the server URL (connects immediately if mounted, or on first OnSurfaceCreated). */
export const setServerUrl: (url: string) => void;

/** Tear down VSync and destroy the Rust OpenLarkMobileHandle completely. */
export const destroy: () => void;
