// Pure presentation helpers: how an item's state, type and numbers are shown.

import type { IconName } from "../design/icons/names";
import { fileExtension, formatBytes, hostOf, percent } from "./format";
import { t, tk } from "./i18n";
import type { Category, DownloadItem, Progress, Status } from "./types";

export type Tone = "accent" | "success" | "warning" | "danger" | "info" | "neutral";
export type ProgressState = "active" | "paused" | "queued" | "completed" | "error";

export interface StatusView {
  label: string;
  /** Longer text for tooltips / the status column (error message, queue position…). */
  detail: string;
  tone: Tone;
  icon: IconName;
  bar: ProgressState;
}

const STATUS: Record<Status, Omit<StatusView, "detail">> = {
  idle: { label: tk("Stopped"), tone: "neutral", icon: "status-paused", bar: "queued" },
  queued: { label: tk("Queued"), tone: "neutral", icon: "status-queued", bar: "queued" },
  connecting: { label: tk("Connecting"), tone: "accent", icon: "status-waiting", bar: "active" },
  downloading: { label: tk("Downloading"), tone: "accent", icon: "status-downloading", bar: "active" },
  retrying: { label: tk("Retrying"), tone: "warning", icon: "status-waiting", bar: "paused" },
  paused: { label: tk("Paused"), tone: "warning", icon: "status-paused", bar: "paused" },
  processing: { label: tk("Processing"), tone: "info", icon: "status-merging", bar: "active" },
  completed: { label: tk("Completed"), tone: "success", icon: "status-completed", bar: "completed" },
  failed: { label: tk("Failed"), tone: "danger", icon: "status-error", bar: "error" },
};

export function statusView(item: DownloadItem, progress?: Progress | null): StatusView {
  const status = progress?.status ?? item.status;
  const base = STATUS[status] ?? STATUS.idle;
  const label = t(base.label);
  let detail = label;
  if (status === "failed" && item.error) detail = item.error;
  else if (status === "processing" && progress?.detail) detail = progress.detail;
  else if (status === "retrying" && progress?.detail) detail = progress.detail;
  else if (status === "connecting") detail = t("Connecting…");
  return { ...base, label, detail };
}

/** Title-row status filter, applied on top of the sidebar view. */
export function matchesFilter(
  status: Status,
  filter: "all" | "active" | "queued" | "completed" | "failed" | "missing",
  fileMissing?: boolean,
): boolean {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return ["connecting", "downloading", "retrying", "processing"].includes(status);
    case "queued":
      return status === "queued" || status === "idle" || status === "paused";
    case "completed":
      return status === "completed";
    case "failed":
      return status === "failed";
    case "missing":
      return status === "completed" && !!fileMissing;
  }
}

/** Safe HTTP(S) source page URL from `pageUrl` or `referer`. */
export function sourcePageUrl(item: Pick<DownloadItem, "media" | "referer">): string | null {
  const raw = (item.media?.pageUrl || item.referer || "").trim();
  if (!raw) return null;
  try {
    const u = new URL(raw);
    return u.protocol === "http:" || u.protocol === "https:" ? u.toString() : null;
  } catch {
    return null;
  }
}

export const isUnfinished = (s: Status) => s !== "completed";
export const canPause = (s: Status) => ["queued", "connecting", "downloading", "retrying", "processing"].includes(s);
export const canResume = (s: Status) => ["idle", "paused", "failed"].includes(s);

/** Done bytes, total and 0..1 fraction (null when the size is unknown). */
export function progressOf(item: DownloadItem, progress?: Progress | null) {
  const done = progress?.downloaded ?? item.downloaded;
  const total = progress?.size ?? item.size ?? null;
  const pct = item.status === "completed" ? 100 : percent(done, total);
  return { done, total, fraction: pct == null ? null : pct / 100, pct };
}

export function formatPct(pct: number | null): string {
  if (pct == null) return "—";
  if (pct >= 100) return "100%";
  return `${pct.toFixed(1)}%`;
}

/** "3.64 GB / 5.83 GB", or just the total once complete. */
export function bytesLine(item: DownloadItem, progress?: Progress | null): string {
  const { done, total } = progressOf(item, progress);
  if (item.status === "completed") return formatBytes(total ?? done);
  if (!total) return done ? formatBytes(done) : "";
  return `${formatBytes(done)} / ${formatBytes(total)}`;
}

// ---- file types -------------------------------------------------------------------

const EXT: Record<string, { icon: IconName; tint: string }> = {};
const add = (exts: string, icon: IconName, tint: string) => exts.split(" ").forEach((e) => (EXT[e] = { icon, tint }));
add("mp4 mkv webm mov avi m4v flv wmv ts m3u8 mpd", "file-video", "--type-video");
add("mp3 m4a flac wav ogg opus aac wma", "file-audio", "--type-audio");
add("jpg jpeg png gif webp avif bmp svg tif tiff heic raw", "file-image", "--type-image");
add("zip rar 7z tar gz xz zst bz2 tgz cab", "file-archive", "--type-archive");
add("pdf", "file-pdf", "--type-document");
add("doc docx txt md rtf odt xls xlsx csv ppt pptx epub", "file-document", "--type-document");
add("exe msi msix appx dmg pkg deb rpm appimage apk", "file-exe", "--type-program");
add("iso img vhd vhdx", "disk-image", "--type-program");
add("ttf otf woff woff2", "file-font", "--type-other");
add("js ts py rs go c cpp java json xml html css sh", "file-code", "--type-other");
add("torrent", "torrent", "--type-other");

export function fileVisual(item: Pick<DownloadItem, "fileName" | "kind" | "category">): { icon: IconName; tint: string } {
  if (item.kind === "torrent") return { icon: "magnet", tint: "--type-archive" };
  const byExt = EXT[fileExtension(item.fileName)];
  if (byExt) return byExt;
  if (item.kind === "video" || item.kind === "hls" || item.kind === "dash" || item.category === "video")
    return { icon: "file-video", tint: "--type-video" };
  if (item.category === "music") return { icon: "file-audio", tint: "--type-audio" };
  return { icon: "file", tint: "--type-other" };
}

const CATEGORY_ICONS: Record<string, IconName> = {
  video: "video",
  music: "music",
  documents: "documents",
  programs: "programs",
  compressed: "compressed",
  images: "images",
  other: "other",
};

// Built-in categories and queues come from the core with English names: show them translated
// while they keep that name (a renamed one shows as typed). Folders on disk keep the real name.
const BUILTIN_NAMES = new Set([
  tk("Video"),
  tk("Music"),
  tk("Documents"),
  tk("Programs"),
  tk("Compressed"),
  tk("Images"),
  tk("Other"),
  tk("Main queue"),
  tk("One at a time"),
]);

/** A category's or queue's name as shown in the UI. */
export const displayName = (name: string): string => (BUILTIN_NAMES.has(name) ? t(name) : name);

/** The category of a set of files (a torrent): the one its largest file belongs to, else "other". */
export function categoryForFiles(files: { path: string; size: number }[], categories: Pick<Category, "id" | "extensions">[]): string {
  const biggest = files.reduce<{ path: string; size: number } | null>((a, f) => (!a || f.size > a.size ? f : a), null);
  const ext = biggest ? fileExtension(biggest.path) : "";
  const match = ext ? categories.find((c) => c.extensions.some((e) => e.replace(/^\./, "").toLowerCase() === ext)) : undefined;
  return match?.id ?? "other";
}

export function categoryIcon(c: Pick<Category, "id" | "builtin">): IconName {
  return CATEGORY_ICONS[c.id] ?? "custom-folder";
}

/** "host · category" meta line under a file name. */
export function metaLine(item: DownloadItem, categories: Category[]): string {
  const host = item.media?.site || hostOf(item.finalUrl || item.url) || (item.url.startsWith("magnet:") ? "BitTorrent" : "");
  const quality = item.media?.quality;
  const cat = displayName(categories.find((c) => c.id === item.category)?.name ?? "");
  return [host, quality || cat].filter(Boolean).join(" · ");
}

// ---- input helpers ------------------------------------------------------------------

const URL_RE = /^(https?|ftps?):\/\/[^\s]+$/i;

export function looksLikeUrl(text: string): boolean {
  const s = text.trim();
  return URL_RE.test(s) || isTorrentLink(s);
}

export function isTorrentLink(url: string): boolean {
  const u = url.trim().toLowerCase();
  return u.startsWith("magnet:?") || /\.torrent(?:[?#].*)?$/.test(u);
}

/** Extract URLs from dropped/pasted text (uri-list or plain text). */
export function extractUrls(text: string, dedupe = true): string[] {
  const out: string[] = [];
  for (const raw of text.split(/[\s\r\n]+/)) {
    const s = raw.trim();
    if (!s || s.startsWith("#")) continue;
    if (looksLikeUrl(s) && (!dedupe || !out.includes(s))) out.push(s);
  }
  return out;
}

export function isYouTubeUrl(raw: string): boolean {
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== "http:" && u.protocol !== "https:") return false;
    const h = u.hostname.toLowerCase();
    return (
      h === "youtu.be" ||
      h === "youtube.com" ||
      h.endsWith(".youtube.com") ||
      h === "youtube-nocookie.com" ||
      h.endsWith(".youtube-nocookie.com")
    );
  } catch {
    return false;
  }
}

export function canonicalYouTubeKey(raw: string): string {
  const trimmed = raw.trim();
  if (!isYouTubeUrl(trimmed)) return trimmed;
  try {
    const u = new URL(trimmed);
    const host = u.hostname.toLowerCase().replace(/^www\./, "").replace(/^m\./, "");
    const parts = u.pathname.split("/").filter(Boolean);
    if (host === "youtu.be" && parts[0]) return `yt:${parts[0]}`;
    const v = u.searchParams.get("v")?.trim();
    if (v) return `yt:${v}`;
    if (parts.length >= 2 && (parts[0] === "shorts" || parts[0] === "live" || parts[0] === "embed")) {
      return `yt:${parts[1]}`;
    }
    const list = u.searchParams.get("list")?.trim();
    if (parts[0] === "playlist" && list) return `yt-pl:${list}`;
    return trimmed;
  } catch {
    return trimmed;
  }
}

export function shortYouTubeLabel(raw: string): string {
  try {
    const u = new URL(raw.trim());
    const host = u.hostname.toLowerCase().replace(/^www\./, "");
    if (host === "youtu.be") return `youtu.be${u.pathname}`;
    const v = u.searchParams.get("v");
    if (v) return `watch?v=${v}`;
    const list = u.searchParams.get("list");
    if (u.pathname === "/playlist" && list) return `playlist?list=${list}`;
    return `${host}${u.pathname}${u.search}`.slice(0, 60);
  } catch {
    return raw;
  }
}

export interface DedupeUrlsResult {
  unique: string[];
  yt: string[];
  other: string[];
  duplicatesRemoved: number;
}

export function dedupeUrls(urls: readonly string[]): DedupeUrlsResult {
  const seen = new Set<string>();
  const unique: string[] = [];
  const yt: string[] = [];
  const other: string[] = [];
  let duplicatesRemoved = 0;
  for (const raw of urls) {
    const s = raw.trim();
    if (!s) continue;
    const isYt = isYouTubeUrl(s);
    const key = isYt ? canonicalYouTubeKey(s) : s;
    if (seen.has(key)) {
      duplicatesRemoved++;
      continue;
    }
    seen.add(key);
    unique.push(s);
    if (isYt) yt.push(s);
    else other.push(s);
  }
  return { unique, yt, other, duplicatesRemoved };
}

export function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  return btoa(bin);
}

/** Middle-truncate a file name keeping its extension. */
export function middleTruncate(name: string, max = 48): string {
  if (name.length <= max) return name;
  const ext = fileExtension(name);
  const tail = ext ? ext.length + 6 : 8;
  return `${name.slice(0, max - tail - 1)}…${name.slice(name.length - tail)}`;
}
