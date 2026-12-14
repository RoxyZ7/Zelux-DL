import { useCallback, useEffect, useMemo, useState } from "react";
import { Segmented } from "../components/Controls";
import { Modal } from "../components/Modal";
import { Icon } from "../design/icons";
import { api, onCoreEvent } from "../lib/api";
import { formatBytes } from "../lib/format";
import { getLocale, t } from "../lib/i18n";
import { displayName } from "../lib/present";
import { useApp } from "../lib/store";
import type { DailyStat, Statistics } from "../lib/types";
import { attempt, toast } from "../lib/ui";

const CATEGORY_COLOR: Record<string, string> = {
  video: "var(--type-video)",
  music: "var(--type-audio)",
  images: "var(--type-image)",
  compressed: "var(--type-archive)",
  documents: "var(--type-document)",
  programs: "var(--type-program)",
  other: "var(--type-other)",
};

function formatDay(isoDate: string, withYear = false): string {
  const d = new Date(`${isoDate}T12:00:00`);
  if (Number.isNaN(d.getTime())) return isoDate;
  return d.toLocaleDateString(getLocale(), {
    day: "numeric",
    month: "short",
    ...(withYear ? { year: "numeric" } : {}),
  });
}

function pctOf(part: number, total: number): number {
  if (total <= 0 || part <= 0) return 0;
  return Math.round((part / total) * 100);
}

export function StatisticsView() {
  const categories = useApp((s) => s.categories);
  const [stats, setStats] = useState<Statistics | null>(null);
  const [mode, setMode] = useState<"chart" | "table">("chart");
  const [activeDay, setActiveDay] = useState<number | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    void api.getStatistics().then(setStats, () => undefined);
  }, []);

  useEffect(() => {
    load();
    let off: (() => void) | undefined;
    void onCoreEvent((e) => {
      if (e.type === "completed") load();
    }).then((u) => (off = u));
    return () => off?.();
  }, [load]);

  const catName = useMemo(() => {
    const map = new Map(categories.map((c) => [c.id, displayName(c.name)]));
    return (id: string) => map.get(id) ?? displayName(id);
  }, [categories]);

  const clear = async () => {
    setBusy(true);
    const ok = await attempt(api.clearStatistics().then(() => true), t("Something went wrong"));
    setBusy(false);
    setConfirmClear(false);
    if (ok) {
      setActiveDay(null);
      load();
      toast(t("Statistics"), { kind: "success" });
    }
  };

  const empty = stats !== null && stats.allTime.files === 0;

  return (
    <div className="stats-view">
      <header className="stats-head">
        <div className="stats-head__text">
          <h1>{t("Statistics")}</h1>
          <p className="stats-head__sub">{t("Summary of completed downloads (kept even after removing from list)")}</p>
        </div>
        <button
          type="button"
          className="btn btn--sm"
          disabled={!stats || empty || busy}
          onClick={() => setConfirmClear(true)}
        >
          <Icon name="delete" size={14} /> {t("Clear statistics…")}
        </button>
      </header>

      {empty ? (
        <div className="empty stats-empty">
          <div className="empty__icon">
            <Icon name="activity" size={28} strokeWidth={1.4} />
          </div>
          <h2>{t("No download history yet")}</h2>
          <p>{t("Completed downloads will appear here automatically.")}</p>
        </div>
      ) : (
        <>
          <section className="stats-strip" aria-label={t("Statistics")}>
            {[
              [t("Today"), stats?.today],
              [t("Last 7 days"), stats?.last7Days],
              [t("Last 30 days"), stats?.last30Days],
              [t("All time"), stats?.allTime],
            ].map(([label, total]) => {
              const m = typeof total === "object" && total ? total : { files: 0, bytes: 0 };
              return (
                <div key={String(label)} className="stats-kpi">
                  <div className="stats-kpi__label">{String(label)}</div>
                  <div className="stats-kpi__val tnum">{formatBytes(m.bytes)}</div>
                  <div className="stats-kpi__files tnum">{t("{count} files", { count: m.files })}</div>
                </div>
              );
            })}
          </section>

          <section className="stats-chart-sec" aria-label={t("Download volume · Last 30 days")}>
            <div className="stats-sec-head">
              <h2>{t("Download volume · Last 30 days")}</h2>
              <Segmented<"chart" | "table">
                size="sm"
                label={t("Download volume · Last 30 days")}
                value={mode}
                onChange={(v) => {
                  setMode(v);
                  setActiveDay(null);
                }}
                options={[
                  { value: "chart", label: t("Chart") },
                  { value: "table", label: t("Table") },
                ]}
              />
            </div>

            {mode === "chart" ? (
              <DailyBarChart
                daily={stats?.daily ?? []}
                activeDay={activeDay}
                onActiveDay={setActiveDay}
              />
            ) : (
              <div className="stats-table-wrap">
                <table className="stats-table">
                  <thead>
                    <tr>
                      <th>{t("Date")}</th>
                      <th className="num">{t("Files")}</th>
                      <th className="num">{t("Size")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {[...(stats?.daily ?? [])].reverse().map((d) => (
                      <tr key={d.date} className={d.files === 0 ? "is-zero" : undefined}>
                        <td>{formatDay(d.date, true)}</td>
                        <td className="num tnum">{d.files}</td>
                        <td className="num tnum">{formatBytes(d.bytes)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>

          <section className="stats-split">
            <div className="stats-panel">
              <h2>{t("Top sites")}</h2>
              {(() => {
                const sites = stats?.topSites ?? [];
                const totalBytes = sites.reduce((sum, s) => sum + s.bytes, 0) || 1;
                const maxBytes = sites[0]?.bytes || 1;
                return (
                  <ul className="stats-bars">
                    {sites.map((s) => (
                      <li key={s.host} className="stats-bar-row">
                        <span className="stats-bar-row__bg" style={{ width: `${Math.max(4, Math.round((s.bytes / maxBytes) * 100))}%` }} />
                        <span className="stats-bar-row__label ellipsis" title={s.host}>{s.host}</span>
                        <span className="stats-bar-row__val tnum">
                          {formatBytes(s.bytes)} · {pctOf(s.bytes, totalBytes)}%
                        </span>
                      </li>
                    ))}
                  </ul>
                );
              })()}
            </div>

            <div className="stats-panel">
              <h2>{t("Top categories")}</h2>
              {(() => {
                const cats = stats?.topCategories ?? [];
                const totalBytes = cats.reduce((sum, c) => sum + c.bytes, 0) || 1;
                const maxBytes = cats[0]?.bytes || 1;
                return (
                  <ul className="stats-bars">
                    {cats.map((c) => {
                      const color = CATEGORY_COLOR[c.category] ?? "var(--type-other)";
                      const label = catName(c.category);
                      return (
                        <li key={c.category} className="stats-bar-row">
                          <span
                            className="stats-bar-row__bg"
                            style={{
                              width: `${Math.max(4, Math.round((c.bytes / maxBytes) * 100))}%`,
                              background: `color-mix(in srgb, ${color} 22%, transparent)`,
                            }}
                          />
                          <span className="stats-bar-row__label ellipsis" title={label}>
                            <span className="stats-cat-dot" style={{ background: color }} />
                            {label}
                          </span>
                          <span className="stats-bar-row__val tnum">
                            {formatBytes(c.bytes)} · {pctOf(c.bytes, totalBytes)}%
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                );
              })()}
            </div>
          </section>
        </>
      )}

      <Modal
        open={confirmClear}
        onClose={() => setConfirmClear(false)}
        width={440}
        title={t("Clear download statistics?")}
        icon={<Icon name="delete" size={18} className="text-danger" />}
        initialFocus="[data-autofocus]"
        footer={
          <>
            <span className="spacer" />
            <button type="button" className="btn btn--ghost" onClick={() => setConfirmClear(false)}>
              {t("Cancel")}
            </button>
            <button type="button" className="btn btn--danger-solid" data-autofocus disabled={busy} onClick={() => void clear()}>
              <Icon name="delete" size={15} /> {t("Clear statistics…")}
            </button>
          </>
        }
      >
        <p className="dialog-text">
          {t("This clears the summary charts only. Your downloaded files and list items will not be deleted.")}
        </p>
      </Modal>
    </div>
  );
}

function DailyBarChart({
  daily,
  activeDay,
  onActiveDay,
}: {
  daily: DailyStat[];
  activeDay: number | null;
  onActiveDay: (i: number | null) => void;
}) {
  const maxBytes = useMemo(() => Math.max(1, ...daily.map((d) => d.bytes)), [daily]);
  const hasAny = daily.some((d) => d.bytes > 0);
  const w = 640;
  const h = 170;
  const left = 56;
  const right = 12;
  const top = 12;
  const bottom = 26;
  const plotW = w - left - right;
  const plotH = h - top - bottom;
  const step = daily.length ? plotW / daily.length : plotW;
  const barW = Math.max(6, step - 4);
  const active = activeDay !== null ? daily[activeDay] : undefined;

  return (
    <div className="stats-chart-wrap">
      {active && (
        <div
          className="stats-tooltip tnum"
          role="status"
          style={{
            left: `${Math.min(82, Math.max(10, ((left + (activeDay! + 0.5) * step) / w) * 100))}%`,
          }}
        >
          <b>{formatDay(active.date, true)}</b>
          <span>
            {formatBytes(active.bytes)} · {t("{count} files", { count: active.files })}
          </span>
        </div>
      )}
      <svg className="stats-svg" viewBox={`0 0 ${w} ${h}`} role="img" aria-label={t("Download volume · Last 30 days")}>
        {[0, 0.5, 1].map((frac) => {
          const y = top + plotH * (1 - frac);
          const label = frac === 0 ? formatBytes(0) : hasAny ? formatBytes(maxBytes * frac) : "";
          return (
            <g key={frac}>
              <line x1={left} x2={w - right} y1={y} y2={y} stroke="var(--viz-gridline)" strokeWidth={1} />
              {label && (
                <text
                  x={left - 8}
                  y={y + 4}
                  textAnchor="end"
                  fill="var(--viz-axis-text)"
                  fontSize={11}
                  className="tnum"
                >
                  {label}
                </text>
              )}
            </g>
          );
        })}

        {daily.map((d, i) => {
          const empty = d.bytes === 0;
          const barH = empty ? 2 : Math.max(4, (d.bytes / maxBytes) * plotH);
          const x = left + i * step + (step - barW) / 2;
          const y = top + plotH - barH;
          const isHot = activeDay === i;
          return (
            <rect
              key={d.date}
              x={x}
              y={y}
              width={barW}
              height={barH}
              rx={empty ? 1 : 3}
              tabIndex={0}
              role="graphics-symbol"
              aria-label={`${formatDay(d.date, true)}: ${formatBytes(d.bytes)}, ${t("{count} files", { count: d.files })}`}
              className={`stats-bar${empty ? " is-empty" : ""}${isHot ? " is-hot" : ""}`}
              onMouseEnter={() => onActiveDay(i)}
              onMouseLeave={() => onActiveDay(null)}
              onFocus={() => onActiveDay(i)}
              onBlur={() => onActiveDay(null)}
            />
          );
        })}

        {[0, 14, 29].map((idx) => {
          const d = daily[idx];
          if (!d) return null;
          const x = left + idx * step + step / 2;
          return (
            <text
              key={d.date}
              x={x}
              y={h - 6}
              textAnchor={idx === 0 ? "start" : idx === 29 ? "end" : "middle"}
              fill="var(--viz-axis-text)"
              fontSize={11}
            >
              {formatDay(d.date)}
            </text>
          );
        })}
      </svg>
    </div>
  );
}
