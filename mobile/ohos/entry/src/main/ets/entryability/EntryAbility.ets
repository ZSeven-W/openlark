import AbilityConstant from '@ohos.app.ability.AbilityConstant';
import UIAbility from '@ohos.app.ability.UIAbility';
import Want from '@ohos.app.ability.Want';
import hilog from '@ohos.hilog';
import window from '@ohos.window';
import openlarkOhos from 'libopenlark_ohos.so';

const LOG_DOMAIN: number = 0x004C;
const LOG_TAG: string = 'OpenLarkAbility';

export default class EntryAbility extends UIAbility {
  private applyWantParams(want: Want): void {
    const params = want.parameters;
    if (!params) {
      return;
    }
    const rawUrl = params['serverUrl'];
    if (typeof rawUrl === 'string' && rawUrl.length > 0) {
      hilog.info(LOG_DOMAIN, LOG_TAG, 'Configured serverUrl from Want: %{public}s', rawUrl);
      AppStorage.setOrCreate<string>('openlarkServerUrl', rawUrl);
      openlarkOhos.setServerUrl(rawUrl);
    }
    const rawModule = params['module'];
    if (typeof rawModule === 'string' && rawModule.length > 0) {
      AppStorage.setOrCreate<string>('openlarkInitialModule', rawModule);
    }
  }

  onCreate(want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onCreate');
    this.applyWantParams(want);
  }

  onNewWant(want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onNewWant');
    this.applyWantParams(want);
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onWindowStageCreate');
    windowStage.getMainWindow((err, mainWindow) => {
      if (err && err.code) {
        hilog.error(LOG_DOMAIN, LOG_TAG, 'getMainWindow failed: %{public}d %{public}s', err.code, err.message);
      } else if (mainWindow) {
        AppStorage.setOrCreate<window.Window>('openlarkMainWindow', mainWindow);
        mainWindow.setWindowLayoutFullScreen(true).catch((fullErr: Error) => {
          hilog.warn(LOG_DOMAIN, LOG_TAG, 'setWindowLayoutFullScreen failed: %{public}s', fullErr.message);
        });
      }

      windowStage.loadContent('pages/Index', (loadErr) => {
        if (loadErr && loadErr.code) {
          hilog.error(
            LOG_DOMAIN,
            LOG_TAG,
            'loadContent pages/Index failed: %{public}d %{public}s',
            loadErr.code,
            loadErr.message
          );
          return;
        }
        hilog.info(LOG_DOMAIN, LOG_TAG, 'Loaded pages/Index');
      });
    });
  }

  onWindowStageDestroy(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onWindowStageDestroy');
  }

  onForeground(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onForeground');
  }

  onBackground(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onBackground');
  }

  onDestroy(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onDestroy - tearing down native host');
    openlarkOhos.destroy();
  }
}
