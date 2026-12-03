import display from '@ohos.display';
import hilog from '@ohos.hilog';
import inputMethod from '@ohos.inputMethod';
import window from '@ohos.window';
import openlarkOhos from 'libopenlark_ohos.so';

const LOG_DOMAIN: number = 0x004C;
const LOG_TAG: string = 'OpenLarkIndex';

interface RectBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

@Entry
@Component
struct Index {
  private mainWindow: window.Window | undefined = undefined;
  private imeController: inputMethod.InputMethodController = inputMethod.getController();
  private imeAttached: boolean = false;
  private imeListenersBound: boolean = false;
  private imeSyncTimer: number = -1;
  private lastDpr: number = 3.0;
  private lastCursorKey: string = '';

  private readonly onAvoidAreaChange = (_data: window.AvoidAreaOptions): void => {
    this.syncDisplayMetrics();
  };

  private readonly onWindowSizeChange = (_size: window.Size): void => {
    this.syncDisplayMetrics();
  };

  private readonly onFoldStatusChange = (_foldStatus: display.FoldStatus): void => {
    this.syncDisplayMetrics();
  };

  private readonly onInsertText = (text: string): void => {
    if (text.length === 0) {
      return;
    }
    openlarkOhos.setPreedit('');
    openlarkOhos.setTextInput(text);
    this.syncImeCursorRect();
  };

  private readonly onDeleteLeft = (length: number): void => {
    const count = Math.max(1, Math.min(length, 64));
    for (let i = 0; i < count; i++) {
      openlarkOhos.sendKeyEvent('backspace', 0);
    }
    this.syncImeCursorRect();
  };

  private readonly onDeleteRight = (length: number): void => {
    const count = Math.max(1, Math.min(length, 64));
    for (let i = 0; i < count; i++) {
      openlarkOhos.sendKeyEvent('delete', 0);
    }
    this.syncImeCursorRect();
  };

  private readonly onSendFunctionKey = (_fnKey: inputMethod.FunctionKey): void => {
    openlarkOhos.setPreedit('');
    openlarkOhos.sendKeyEvent('enter', 0);
    this.syncImeState();
  };

  private readonly onSendKeyboardStatus = (status: inputMethod.KeyboardStatus): void => {
    if (status === inputMethod.KeyboardStatus.HIDE) {
      openlarkOhos.setPreedit('');
    }
    this.syncDisplayMetrics();
  };

  private readonly onSetPreviewText = (text: string, _range: inputMethod.Range): void => {
    openlarkOhos.setPreedit(text);
    this.syncImeCursorRect();
  };

  private readonly onFinishTextPreview = (): void => {
    openlarkOhos.setPreedit('');
    this.syncImeCursorRect();
  };

  aboutToAppear(): void {
    this.mainWindow = AppStorage.get<window.Window>('openlarkMainWindow');
    if (this.mainWindow) {
      this.mainWindow.on('avoidAreaChange', this.onAvoidAreaChange);
      this.mainWindow.on('windowSizeChange', this.onWindowSizeChange);
    }
    try {
      display.on('foldStatusChange', this.onFoldStatusChange);
    } catch (err) {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'display.on(foldStatusChange) unavailable: %{public}s', String(err));
    }

    this.syncDisplayMetrics();
    this.startImePolling();
  }

  aboutToDisappear(): void {
    this.stopImePolling();
    this.detachIme();

    if (this.mainWindow) {
      try {
        this.mainWindow.off('avoidAreaChange', this.onAvoidAreaChange);
        this.mainWindow.off('windowSizeChange', this.onWindowSizeChange);
      } catch (err) {
        hilog.warn(LOG_DOMAIN, LOG_TAG, 'window listener cleanup warning: %{public}s', String(err));
      }
    }
    try {
      display.off('foldStatusChange', this.onFoldStatusChange);
    } catch (err) {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'foldStatusChange cleanup warning: %{public}s', String(err));
    }
  }

  private getCurrentDpr(): number {
    try {
      const def = display.getDefaultDisplaySync();
      if (def && def.densityPixels > 0.25) {
        this.lastDpr = def.densityPixels;
        return def.densityPixels;
      }
    } catch (err) {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'getDefaultDisplaySync failed: %{public}s', String(err));
    }
    return this.lastDpr;
  }

  private pushRectIfValid(dst: number[], rect: RectBox, dpr: number): void {
    if (rect.width > 0 && rect.height > 0) {
      dst.push(rect.left / dpr, rect.top / dpr, rect.width / dpr, rect.height / dpr);
    }
  }

  private syncDisplayMetrics(): void {
    const dpr = this.getCurrentDpr();
    let safeTop = 0;
    let safeRight = 0;
    let safeBottom = 0;
    let safeLeft = 0;
    const occlusions: number[] = [];
    const divisions: number[] = [];

    if (this.mainWindow) {
      const mergeAvoidEdges = (areaType: window.AvoidAreaType): window.AvoidArea | undefined => {
        try {
          const area = this.mainWindow!.getWindowAvoidArea(areaType);
          if (area.visible) {
            safeTop = Math.max(safeTop, area.topRect.height / dpr);
            safeBottom = Math.max(safeBottom, area.bottomRect.height / dpr);
            safeLeft = Math.max(safeLeft, area.leftRect.width / dpr);
            safeRight = Math.max(safeRight, area.rightRect.width / dpr);
          }
          return area;
        } catch (err) {
          hilog.warn(LOG_DOMAIN, LOG_TAG, 'getWindowAvoidArea(%{public}d) failed: %{public}s', areaType, String(err));
          return undefined;
        }
      };

      mergeAvoidEdges(window.AvoidAreaType.TYPE_SYSTEM);
      mergeAvoidEdges(window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR);
      mergeAvoidEdges(window.AvoidAreaType.TYPE_KEYBOARD);

      const cutoutArea = mergeAvoidEdges(window.AvoidAreaType.TYPE_CUTOUT);
      if (cutoutArea) {
        this.pushRectIfValid(occlusions, cutoutArea.topRect, dpr);
        this.pushRectIfValid(occlusions, cutoutArea.rightRect, dpr);
        this.pushRectIfValid(occlusions, cutoutArea.bottomRect, dpr);
        this.pushRectIfValid(occlusions, cutoutArea.leftRect, dpr);
      }
    }

    try {
      if (display.isFoldable()) {
        const creaseRegion = display.getCurrentFoldCreaseRegion();
        if (creaseRegion && creaseRegion.creaseRects) {
          for (let i = 0; i < creaseRegion.creaseRects.length; i++) {
            this.pushRectIfValid(divisions, creaseRegion.creaseRects[i], dpr);
          }
        }
      }
    } catch (err) {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'getCurrentFoldCreaseRegion unavailable: %{public}s', String(err));
    }

    openlarkOhos.setDisplayMetrics(
      dpr,
      safeTop,
      safeRight,
      safeBottom,
      safeLeft,
      safeTop,
      safeRight,
      safeBottom,
      safeLeft,
      occlusions,
      divisions
    );
  }

  private bindImeListeners(): void {
    if (this.imeListenersBound) {
      return;
    }
    this.imeController.on('insertText', this.onInsertText);
    this.imeController.on('deleteLeft', this.onDeleteLeft);
    this.imeController.on('deleteRight', this.onDeleteRight);
    this.imeController.on('sendFunctionKey', this.onSendFunctionKey);
    this.imeController.on('sendKeyboardStatus', this.onSendKeyboardStatus);
    try {
      this.imeController.on('setPreviewText', this.onSetPreviewText);
      this.imeController.on('finishTextPreview', this.onFinishTextPreview);
    } catch (err) {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'PreviewText IME callbacks unavailable: %{public}s', String(err));
    }
    this.imeListenersBound = true;
  }

  private unbindImeListeners(): void {
    if (!this.imeListenersBound) {
      return;
    }
    this.imeController.off('insertText', this.onInsertText);
    this.imeController.off('deleteLeft', this.onDeleteLeft);
    this.imeController.off('deleteRight', this.onDeleteRight);
    this.imeController.off('sendFunctionKey', this.onSendFunctionKey);
    this.imeController.off('sendKeyboardStatus', this.onSendKeyboardStatus);
    try {
      this.imeController.off('setPreviewText', this.onSetPreviewText);
      this.imeController.off('finishTextPreview', this.onFinishTextPreview);
    } catch (_err) {
      // Ignore on devices without preview-text support.
    }
    this.imeListenersBound = false;
  }

  private syncImeCursorRect(): void {
    if (!this.imeAttached) {
      return;
    }
    const rect = openlarkOhos.getImeCursorRect();
    if (!rect || rect.length < 4) {
      return;
    }
    const dpr = this.getCurrentDpr();
    let winLeft = 0;
    let winTop = 0;
    if (this.mainWindow) {
      try {
        const props = this.mainWindow.getWindowProperties();
        winLeft = props.windowRect.left;
        winTop = props.windowRect.top;
      } catch (_err) {
        // Default to origin 0,0 when window rect is unavailable.
      }
    }

    const cursorInfo: inputMethod.CursorInfo = {
      left: Math.round(winLeft + rect[0] * dpr),
      top: Math.round(winTop + rect[1] * dpr),
      width: Math.max(2, Math.round(rect[2] * dpr)),
      height: Math.max(16, Math.round(rect[3] * dpr))
    };
    const key = `${cursorInfo.left},${cursorInfo.top},${cursorInfo.width},${cursorInfo.height}`;
    if (key === this.lastCursorKey) {
      return;
    }
    this.lastCursorKey = key;
    this.imeController.updateCursor(cursorInfo).catch((err: Error) => {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'IME updateCursor failed: %{public}s', err.message);
    });
  }

  private attachIme(): void {
    if (this.imeAttached) {
      this.syncImeCursorRect();
      return;
    }
    const textConfig: inputMethod.TextConfig = {
      inputAttribute: {
        textInputType: inputMethod.TextInputType.TEXT,
        enterKeyType: inputMethod.EnterKeyType.NEWLINE
      }
    };
    this.imeAttached = true;
    this.imeController.attach(true, textConfig).then(() => {
      this.bindImeListeners();
      this.syncImeCursorRect();
    }).catch((err: Error) => {
      this.imeAttached = false;
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'IME attach failed: %{public}s', err.message);
    });
  }

  private detachIme(): void {
    if (!this.imeAttached) {
      return;
    }
    this.imeAttached = false;
    this.lastCursorKey = '';
    openlarkOhos.setPreedit('');
    this.unbindImeListeners();
    this.imeController.detach().catch((err: Error) => {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'IME detach failed: %{public}s', err.message);
    });
  }

  private syncImeState(): void {
    const wants = openlarkOhos.wantsTextInput();
    if (wants) {
      this.attachIme();
    } else if (this.imeAttached) {
      this.detachIme();
    }
  }

  private startImePolling(): void {
    if (this.imeSyncTimer !== -1) {
      return;
    }
    this.imeSyncTimer = setInterval(() => {
      this.syncImeState();
    }, 120);
  }

  private stopImePolling(): void {
    if (this.imeSyncTimer !== -1) {
      clearInterval(this.imeSyncTimer);
      this.imeSyncTimer = -1;
    }
  }

  build() {
    Stack() {
      XComponent({
        id: 'openlark_xcomponent',
        type: XComponentType.SURFACE,
        libraryname: 'openlark_ohos'
      })
        .width('100%')
        .height('100%')
        .focusable(true)
        .defaultFocus(true)
        .onLoad(() => {
          hilog.info(LOG_DOMAIN, LOG_TAG, 'OpenLark XComponent loaded');
          const serverUrl = AppStorage.get<string>('openlarkServerUrl');
          if (serverUrl && serverUrl.length > 0) {
            openlarkOhos.connectServer(serverUrl);
          }
          const initialModule = AppStorage.get<string>('openlarkInitialModule');
          if (initialModule && initialModule.length > 0) {
            openlarkOhos.switchModule(initialModule);
          }
          this.syncDisplayMetrics();
        })
        .onTouch((event: TouchEvent) => {
          if (event.type === TouchType.Up) {
            setTimeout(() => {
              this.syncImeState();
            }, 16);
          }
        })
    }
    .width('100%')
    .height('100%')
    .backgroundColor(Color.White)
  }
}
