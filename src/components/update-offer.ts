// Update flow shared by the startup toast and the Settings card: offer the
// rolling nightly build, run the in-app install (Rust downloads the release
// asset), then hand off — Windows closes the app for the running installer,
// macOS offers a relaunch onto the freshly swapped bundle.

import { api, errorMessage } from "../api";
import { t } from "../i18n";
import type { UpdateInfo } from "../types";
import { toast, type ToastHandle } from "./toast";

/** One install at a time; the progress toast replaces nothing else. */
let installing = false;

export function updateLabel(info: UpdateInfo): string {
  return info.latest_build != null
    ? t("update.availableBuild", { build: info.latest_build })
    : t("settings.updateAvailableNoNumber");
}

/** Sticky toast offering the in-app install (release page as fallback). */
export function offerUpdate(info: UpdateInfo): void {
  if (installing) return;
  const url = info.download_url;
  toast(updateLabel(info), {
    sticky: true,
    action: url
      ? { label: t("update.install"), onClick: () => void startInstall(url) }
      : {
          label: t("settings.openDownloadPage"),
          onClick: () =>
            void api.openReleaseUrl(info.release_url).catch((err) =>
              toast(errorMessage(err), { error: true }),
            ),
        },
  });
}

/** Download + install; progress, result and error toasts. */
export async function startInstall(downloadUrl: string): Promise<void> {
  if (installing) return;
  installing = true;
  const progress: ToastHandle = toast(t("update.installing"), { sticky: true });
  try {
    const reply = await api.installUpdate(downloadUrl);
    progress.remove();
    if (reply.app_closing) {
      // Windows: the NSIS setup is running; close so it can replace files.
      toast(t("update.installerLaunched"), { sticky: true });
      window.setTimeout(() => {
        void api.exitApp().catch(() => undefined);
      }, 1500);
    } else if (reply.restart_required) {
      // macOS: the bundle is already replaced in place.
      toast(t("update.installedRestart"), {
        sticky: true,
        action: {
          label: t("update.restart"),
          onClick: () =>
            void api.restartApp().catch((err) => toast(errorMessage(err), { error: true })),
        },
      });
    } else {
      toast(t("update.installed"));
    }
  } catch (err) {
    progress.remove();
    toast(errorMessage(err), { error: true, timeout: 10000 });
  } finally {
    installing = false;
  }
}
