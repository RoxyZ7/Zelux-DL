// UI Zoom helpers (80%–200%, native WebView zoom in Tauri with CSS fallback in browser preview).

import { patchSettings } from "./actions";
import { api, inTauri } from "./api";
import { t } from "./i18n";
import { useApp } from "./store";
import { useUi } from "./ui";

export const ZOOM_STEPS = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0] as const;

export function clampZoom(scale: number): number {
  if (!Number.isFinite(scale)) return 1.0;
  return Math.min(2.0, Math.max(0.8, Math.round(scale * 100) / 100));
}

export function stepZoom(current: number, dir: 1 | -1): number {
  const z = clampZoom(current);
  let idx = ZOOM_STEPS.findIndex((s) => Math.abs(s - z) < 0.015);
  if (idx < 0) {
    idx = ZOOM_STEPS.reduce<number>((best, s, i) => (Math.abs(s - z) < Math.abs(ZOOM_STEPS[best] - z) ? i : best), 2);
  }
  const next = Math.min(ZOOM_STEPS.length - 1, Math.max(0, idx + dir));
  return ZOOM_STEPS[next];
}

export function formatZoom(scale: number): string {
  return `${Math.round(clampZoom(scale) * 100)}%`;
}

export async function applyZoom(scale: number): Promise<void> {
  const z = clampZoom(scale);
  if (inTauri) {
    await api.setZoom(z).catch(() => {});
  } else if (typeof document !== "undefined") {
    document.documentElement.style.setProperty("--ui-zoom", String(z));
    document.documentElement.style.zoom = z === 1 ? "" : String(z);
  }
}

export async function changeZoom(scale: number, opts?: { showHud?: boolean }): Promise<number> {
  const z = clampZoom(scale);
  await applyZoom(z);
  if (opts?.showHud) {
    useUi.getState().showZoomHud(z, t("Interface size"));
  }
  if (useApp.getState().settings) {
    void patchSettings({ appearance: { zoom: z } });
  }
  return z;
}
