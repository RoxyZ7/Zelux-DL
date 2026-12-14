import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { RateField, Switch } from "../components/Controls";
import { IconButton } from "../components/IconButton";
import { useItemDetails } from "../components/useItemDetails";
import { ConnectionLanes, FileMap, FileTile, ProgressBar, SpeedChart } from "../components/Visuals";
import { WindowFrame } from "../components/WindowFrame";
import { Icon } from "../design/icons";
import { api, inTauri } from "../lib/api";
import { formatBytes, formatDuration, formatSpeed } from "../lib/format";
import { t, tr } from "../lib/i18n";
import { openUrl } from "../lib/links";
import { canPause, formatPct, progressOf, sourcePageUrl, statusView } from "../lib/present";
import { useApp } from "../lib/store";
import { attempt, toast } from "../lib/ui";
import { copyText, win } from "../lib/win";

const DETAILS_COLLAPSED_KEY = "detailsCollapsed";

export default function DetailsWindow({ id, simple }: { id: string; simple?: boolean }) {
  const item = useApp((s) => s.items[id]);
  const progress = useApp((s) => s.progress[id]);
  const settings = useApp((s) => s.settings);
  const details = useItemDetails(id, 500);
  const [pinned, setPinned] = useState(false);
  const [limitDraft, setLimitDraft] = useState<number | null>(null);
  const [techCollapsed, setTechCollapsed] = useState<boolean>(() => {
    try {
      return localStorage.getItem(DETAILS_COLLAPSED_KEY) === "true";
    } catch {
      return false;
    }
  });
  const expandedHeightRef = useRef<number>(simple ? 420 : 600);

  useEffect(() => {
    if (!inTauri || !techCollapsed) return;
    let alive = true;
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow, LogicalSize }) => {
      if (!alive) return;
      const w = getCurrentWindow();
      const size = await w.innerSize();
      const factor = await w.scaleFactor();
      const logicalW = Math.round(size.width / factor);
      const logicalH = Math.round(size.height / factor);
      if (logicalH > 380) expandedHeightRef.current = logicalH;
      await w.setSize(new LogicalSize(logicalW, simple ? 280 : 320));
    });
    return () => {
      alive = false;
    };
  }, [simple, techCollapsed]);

  const toggleTech = () => {
    const next = !techCollapsed;
    setTechCollapsed(next);
    try {
      localStorage.setItem(DETAILS_COLLAPSED_KEY, String(next));
    } catch {}
    if (!next && inTauri) {
      void import("@tauri-apps/api/window").then(async ({ getCurrentWindow, LogicalSize }) => {
        const w = getCurrentWindow();
        const size = await w.innerSize();
        const factor = await w.scaleFactor();
        await w.setSize(new LogicalSize(Math.round(size.width / factor), expandedHeightRef.current));
      });
    }
  };

  if (!item)
    return (
      <WindowFrame kind="details" title={t("Download details")}>
        <div className="wempty">
          <Icon name="info" size={22} />
          <p>{t("This download no longer exists.")}</p>
        </div>
      </WindowFrame>
    );

  const sv = statusView(item, progress);
  const p = progressOf(item, progress);
  const status = progress?.status ?? item.status;
  const segments = details?.segments ?? [];
  const active = segments.filter((s) => s.state === "active" && s.pos < s.end).length;
  const unit = item.kind === "hls" || item.kind === "dash" ? "segments" : "bytes";
  const history = details?.speedHistory.slice(-60) ?? [];
  const limit = limitDraft ?? item.speedLimit;
  const speed = progress?.speed ?? 0;
  const samples = history.length ? [...history.slice(0, -1), speed || history[history.length - 1]] : [];
  const avg = history.length ? history.reduce((a, b) => a + b, 0) / history.length : 0;
  const sourceUrl = sourcePageUrl(item);

  const setLimit = (bps: number) => {
    setLimitDraft(bps);
    void attempt(api.updateItem(id, { speedLimit: bps }), t("Could not set the limit"));
  };

  return (
    <WindowFrame
      kind="details"
      minimizable
      className={`details${techCollapsed ? " details--collapsed" : ""}`}
      icon={<Icon name={sv.icon} size={16} className={`text-${sv.tone === "neutral" ? "tertiary" : sv.tone}`} />}
      title={`${sv.label}${p.pct != null && status !== "completed" ? ` · ${Math.floor(p.pct)}%` : ""} · ${item.fileName}`}
      actions={
        <IconButton
          icon="pin"
          size={15}
          label={pinned ? t("Unpin from top") : t("Keep on top")}
          pressed={pinned}
          onClick={() => {
            setPinned(!pinned);
            void win.setAlwaysOnTop(!pinned);
          }}
        />
      }
    >
      <div className="hero">
        <FileTile item={item} size={44} thumbWidth={72} />
        <div className="grow">
          <div className="hero__name ellipsis" title={item.fileName}>
            {item.fileName}
          </div>
          <div className="hero__url">
            <Icon name="link" size={13} />
            <span className="ellipsis selectable">{item.finalUrl || item.url}</span>
            <button type="button" className="kv__copy" aria-label={t("Copy address")} data-tip={t("Copy address")} onClick={() => void copyText(item.url)}>
              <Icon name="copy" size={13} />
            </button>
            {sourceUrl && sourceUrl !== item.url && sourceUrl !== item.finalUrl && (
              <button
                type="button"
                className="kv__copy"
                aria-label={t("Open source page")}
                data-tip={t("Open source page")}
                onClick={() => void attempt(openUrl(sourceUrl))}
              >
                <Icon name="globe" size={13} />
              </button>
            )}
          </div>
        </div>
        {status === "completed" && item.fileMissing ? (
          <span className="badge badge--missing" data-tip={t("This file is no longer on disk")}>
            <span className="status-dot status-dot--missing" />
            {t("File missing")}
          </span>
        ) : (
          <span className={`badge badge--${sv.tone === "neutral" ? "" : sv.tone}`} data-tip={sv.detail}>
            {status === "downloading" ? <span className="status-dot status-dot--live" /> : <Icon name={sv.icon} size={12} strokeWidth={2} />}
            {sv.label}
          </span>
        )}
        {item.resumable !== false && (
          <span className="badge badge--success">
            <Icon name="shield" size={12} strokeWidth={2} /> {t("Resumable")}
          </span>
        )}
      </div>

      <div className="meter">
        <div className="meter__row">
          <div className="pct tnum">
            {p.pct == null ? "—" : formatPct(p.pct).replace("%", "")}
            <small>%</small>
          </div>
          <div className="of tnum">
            {tr("{done} of {total}", { done: <b>{formatBytes(p.done)}</b>, total: formatBytes(p.total) })}
          </div>
          <div className="kpis">
            <div>
              <div className="kpi__k">{t("Speed")}</div>
              <div className="kpi__v tnum">{formatSpeed(speed)}</div>
            </div>
            <div>
              <div className="kpi__k">{t("Time left")}</div>
              <div className="kpi__v tnum">{status === "downloading" ? formatDuration(progress?.etaSecs) : "—"}</div>
            </div>
            <div>
              <div className="kpi__k">{t("Connections")}</div>
              <div className="kpi__v tnum">
                {active}
                <small> / {item.connections}</small>
              </div>
            </div>
          </div>
        </div>
        <ProgressBar value={p.fraction} state={sv.bar} size="thick" label={t("Progress")} />
        <div className="details__tech-bar">
          <button
            type="button"
            className="disclose details__disclose"
            aria-expanded={!techCollapsed}
            data-tip={techCollapsed ? t("Show technical details") : t("Hide file map & connections")}
            onClick={toggleTech}
          >
            <Icon name={techCollapsed ? "chevron-down" : "chevron-up"} size={14} />
            <span>{techCollapsed ? t("Show technical details") : t("Hide file map & connections")}</span>
          </button>
        </div>
        <AnimatePresence initial={false}>
          {!techCollapsed && (
            <motion.div
              key="details-map"
              className="map"
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.18, ease: [0.16, 1, 0.3, 1] }}
              style={{ overflow: "hidden" }}
            >
              <span>{t("File map")}</span>
              <FileMap segments={segments} size={item.size ?? 0} unit={unit} />
              <span className="tnum">{t("{count} segments", { count: segments.length })}</span>
            </motion.div>
          )}
        </AnimatePresence>
        {status === "failed" && item.error && (
          <div className="banner banner--danger">
            <Icon name="status-error" size={16} />
            <span>{item.error}</span>
          </div>
        )}
      </div>

      <AnimatePresence initial={false}>
        {!techCollapsed && (
          <motion.div
            key="details-panel"
            className={`panel${simple ? " panel--single" : ""}`}
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: "auto" }}
            exit={{ opacity: 0, height: 0 }}
            transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
            style={{ overflow: "hidden" }}
          >
            <div className="panel__conn">
              <div className="ph">{t("Connections")}</div>
              {status === "completed" ? <p className="lanes__empty">{t("Download complete.")}</p> : <ConnectionLanes segments={segments} max={12} unit={unit} />}
            </div>
            {!simple && (
              <div className="panel__speed">
                <div className="ph">
                  {t("Speed")} <span>{t("last 60 s")}</span>
                </div>
                <SpeedChart samples={samples} height={150} />
                <div className="sstats">
                  <div className="sstat">
                    <div className="k">{t("Now")}</div>
                    <div className="v tnum">{formatSpeed(speed)}</div>
                  </div>
                  <div className="sstat">
                    <div className="k">{t("Average")}</div>
                    <div className="v tnum">{formatSpeed(avg)}</div>
                  </div>
                  <div className="sstat">
                    <div className="k">{t("Peak")}</div>
                    <div className="v tnum">{formatSpeed(Math.max(0, ...history))}</div>
                  </div>
                </div>
              </div>
            )}
          </motion.div>
        )}
      </AnimatePresence>

      <footer className="dialog__footer">
        <label className="opt" data-tip={limit === 0 && settings?.downloads.speedLimiterEnabled ? t("Also shares the global {speed} limit (Settings → Speed & queues)", { speed: formatSpeed(settings.downloads.speedLimit) }) : undefined}>
          <Switch checked={limit > 0} label={t("Limit speed")} onChange={(on) => setLimit(on ? limit || 2 * 1024 * 1024 : 0)} />
          {t("Limit")}
          {limit === 0 && settings?.downloads.speedLimiterEnabled && <span className="text-tertiary"> {t("(global {speed} applies)", { speed: formatSpeed(settings.downloads.speedLimit) })}</span>}
        </label>
        {limit > 0 && <RateField value={limit} onCommit={setLimit} label={t("Speed limit")} width={120} />}
        <span className="spacer" />
        {status !== "completed" && (
          <button
            type="button"
            className="btn btn--ghost"
            data-tip={t("Paused — temporary file kept")}
            onClick={async () => {
              if (canPause(status)) {
                await attempt(api.pauseItems([id]), t("Could not pause"));
              }
              toast(t("Paused — temporary file kept"), { ms: 2500 });
              void win.close();
            }}
          >
            {t("Pause & close")}
          </button>
        )}
        <button type="button" className="btn" onClick={() => void attempt(api.revealItem(id), t("Could not open the folder"))}>
          <Icon name="folder-open" size={15} /> {t("Folder")}
        </button>
        {status === "completed" ? (
          <button type="button" className="btn btn--primary" onClick={() => void attempt(api.openItem(id), t("Could not open the file"))}>
            <Icon name="open-file" size={15} /> {t("Open")}
          </button>
        ) : canPause(status) ? (
          <button type="button" className="btn btn--primary" onClick={() => void attempt(api.pauseItems([id]), t("Could not pause"))}>
            <Icon name="pause" size={15} /> {t("Pause")}
          </button>
        ) : (
          <button type="button" className="btn btn--primary" onClick={() => void attempt(api.startItems([id]), t("Could not resume"))}>
            <Icon name="resume" size={15} /> {t("Resume")}
          </button>
        )}
      </footer>
    </WindowFrame>
  );
}
