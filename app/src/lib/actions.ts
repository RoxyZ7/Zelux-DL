// User-level actions shared by the toolbar, context menu, keyboard shortcuts and dialogs.

import { api } from "./api";
import { t } from "./i18n";
import { openUrl } from "./links";
import { canPause, canResume, dedupeUrls, isTorrentLink, sourcePageUrl } from "./present";
import { hexEncode } from "./route";
import { useApp } from "./store";
import type { Settings } from "./types";
import { attempt, toast, useUi } from "./ui";
import { copyText } from "./win";

const items = (ids: string[]) => ids.map((id) => useApp.getState().items[id]).filter(Boolean);

export const actions = {
  resume: (ids: string[]) => {
    const go = items(ids).filter((i) => canResume(i.status) || i.status === "queued").map((i) => i.id);
    if (go.length) void attempt(api.startItems(go), t("Could not resume"));
  },
  pause: (ids: string[]) => {
    const stop = items(ids).filter((i) => canPause(i.status)).map((i) => i.id);
    if (stop.length) void attempt(api.pauseItems(stop), t("Could not pause"));
  },
  toggle: (ids: string[]) => {
    const list = items(ids);
    if (list.some((i) => canPause(i.status))) actions.pause(ids);
    else actions.resume(ids);
  },
  pauseAll: () => void attempt(api.pauseAll(), t("Could not stop downloads")),
  startAll: () => {
    const go = Object.values(useApp.getState().items)
      .filter((i) => !i.trashed && (canResume(i.status) || i.status === "queued"))
      .sort((a, b) => a.position - b.position || a.addedAt - b.addedAt)
      .map((i) => i.id);
    if (go.length) void attempt(api.startItems(go), t("Could not resume"));
  },

  /** Delete honoring settings.general.confirmDelete; items in trash are deleted permanently. */
  requestDelete: (ids: string[], withFiles = false) => {
    if (!ids.length) return;
    const st = useApp.getState();
    const inTrash = st.view.kind === "trash";
    if (st.settings?.general.confirmDelete || withFiles || inTrash) {
      useUi.getState().openDialog({ kind: "delete", ids, trash: inTrash, withFiles });
      return;
    }
    void actions.delete(ids, false, !(st.settings?.general.useTrash ?? true));
  },
  delete: async (ids: string[], deleteFiles: boolean, permanent: boolean) => {
    await attempt(api.deleteItems(ids, deleteFiles, permanent), t("Could not delete"));
    useApp.getState().select([]);
  },
  restore: async (ids: string[]) => {
    const unfinished = items(ids).filter((i) => i.status !== "completed").length;
    try {
      await api.restoreItems(ids);
    } catch (e) {
      toast(t("Could not restore"), { kind: "error", body: e instanceof Error ? e.message : String(e) });
      return;
    }
    toast(ids.length > 1 ? t("{count} downloads restored", { count: ids.length }) : t("Download restored"), {
      kind: "success",
      body: unfinished ? t("Press Resume to continue where it stopped.") : undefined,
      ms: 3500,
    });
  },

  open: (id: string) => void attempt(api.openItem(id), t("Could not open the file")),
  reveal: (id: string) => void attempt(api.revealItem(id), t("Could not open the folder")),
  openSourcePage: (id: string) => {
    const it = useApp.getState().items[id];
    const url = it ? sourcePageUrl(it) : null;
    if (url) void attempt(openUrl(url));
  },
  details: (id: string) => void attempt(api.openDetails(id), t("Could not open details")),
  redownload: (id: string) => void attempt(api.redownload(id), t("Could not restart the download")),
  copyLinks: async (ids: string[]) => {
    const urls = items(ids).map((i) => i.url);
    if (await copyText(urls.join("\n"))) toast(urls.length > 1 ? t("{count} links copied", { count: urls.length }) : t("Link copied"), { kind: "success", ms: 2200 });
  },
  moveToCategory: (ids: string[], category: string) =>
    void attempt(Promise.all(ids.map((id) => api.updateItem(id, { category }))), t("Could not move to category")),
  moveToQueue: (ids: string[], queueId: string | null) => void attempt(api.assignToQueue(ids, queueId), t("Could not move to queue")),
  moveInQueue: (ids: string[], delta: number) => void attempt(api.moveInQueue(ids, delta), t("Could not reorder")),

  /** Primary activation: open finished files (or warn if missing), show details for everything else. */
  activate: (id: string) => {
    const it = useApp.getState().items[id];
    if (!it) return;
    if (it.status === "completed") {
      if (it.fileMissing) {
        toast(t("This file is no longer on disk"), {
          action: { label: t("Redownload"), run: () => actions.redownload(id) },
        });
        return;
      }
      actions.open(id);
    } else {
      actions.details(id);
    }
  },

  addUrl: async (url: string) => {
    if (isTorrentLink(url)) {
      await attempt(api.openWindow("torrent", hexEncode(url.trim())), t("Could not open the torrent"));
      return true;
    }
    return (await attempt(api.addUrl({ url }), t("Could not add the address"))) !== undefined;
  },
  openUrls: async (urls: readonly string[]): Promise<boolean> => {
    const { unique, yt, other, duplicatesRemoved } = dedupeUrls(urls);
    if (!unique.length) return false;
    if (unique.length === 1) return actions.addUrl(unique[0]);
    if (yt.length > 0 && other.length === 0) {
      return (await attempt(api.openVideoUrls(yt, duplicatesRemoved), t("Could not add the video"))) !== undefined;
    }
    if (yt.length > 0 && other.length > 0) {
      toast(t("Split {yt} YouTube links and {other} file links", { yt: yt.length, other: other.length }), { ms: 4000 });
      const ytOk = yt.length === 1
        ? await actions.addUrl(yt[0])
        : (await attempt(api.openVideoUrls(yt, duplicatesRemoved), t("Could not add the video"))) !== undefined;
      let otherOk = true;
      if (other.length === 1) {
        otherOk = await actions.addUrl(other[0]);
      } else {
        const batch = await attempt(api.batchFromText(other.join("\n")), t("Could not add the links"));
        otherOk = !!(batch && (await attempt(api.openWindow("batch", batch.id), t("Could not open the link list"))) !== undefined);
      }
      return ytOk && otherOk;
    }
    const batch = await attempt(api.batchFromText(other.join("\n")), t("Could not add the links"));
    if (!batch) return false;
    return (await attempt(api.openWindow("batch", batch.id), t("Could not open the link list"))) !== undefined;
  },
  openAddUrl: () => void attempt(api.openWindow("addurl"), t("Could not open Add URL")),
  toggleLimiter: async () => {
    const on = await attempt(api.toggleSpeedLimiter(), t("Could not toggle the speed limiter"));
    if (on !== undefined) toast(on ? t("Speed limiter on") : t("Speed limiter off"), { ms: 1800 });
  },
  toggleMini: () => void attempt(api.toggleMini(), t("Could not open the mini window")),
};

/** Patch settings and apply the result locally (the core also broadcasts settingsChanged). */
export async function patchSettings(patch: DeepPartial<Settings>) {
  const s = await attempt(api.updateSettings(patch), t("Could not save settings"));
  if (s) useApp.getState().applySettings(s);
  return s;
}

export type DeepPartial<T> = { [K in keyof T]?: T[K] extends (infer U)[] ? U[] : T[K] extends object ? DeepPartial<T[K]> : T[K] };
