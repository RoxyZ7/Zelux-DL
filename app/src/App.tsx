import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { lazy, Suspense, useEffect, useState } from "react";
import { MenuHost } from "./components/MenuHost";
import { ToastHost } from "./components/ToastHost";
import { TooltipHost } from "./components/TooltipHost";
import { setLanguage, t } from "./lib/i18n";
import { applyPreviewParams } from "./lib/previewParams";
import { type Route, parseRoute } from "./lib/route";
import { api } from "./lib/api";
import { useApp } from "./lib/store";
import { attempt, useUi } from "./lib/ui";
import { applyZoom, changeZoom, clampZoom, formatZoom, stepZoom } from "./lib/zoom";
import { MainWindow } from "./views/MainWindow";

// Secondary windows are separate webviews; each only loads its own chunk.
const CaptureWindow = lazy(() => import("./windows/CaptureWindow"));
const AddUrlWindow = lazy(() => import("./windows/AddUrlWindow"));
const BatchWindow = lazy(() => import("./windows/BatchWindow"));
const VideoWindow = lazy(() => import("./windows/VideoWindow"));
const TorrentWindow = lazy(() => import("./windows/TorrentWindow"));
const ModelWindow = lazy(() => import("./windows/ModelWindow"));
const CompleteWindow = lazy(() => import("./windows/CompleteWindow"));
const DetailsWindow = lazy(() => import("./windows/DetailsWindow"));
const MiniWindow = lazy(() => import("./windows/MiniWindow"));
const DropzoneWindow = lazy(() => import("./windows/DropzoneWindow"));

function View({ route }: { route: Route }) {
  switch (route.name) {
    case "main":
      return <MainWindow />;
    case "capture":
      return <CaptureWindow id={route.id} />;
    case "addurl":
      return <AddUrlWindow />;
    case "batch":
      return <BatchWindow id={route.id} />;
    case "video":
      return <VideoWindow id={route.id} />;
    case "torrent":
      return <TorrentWindow source={route.source} />;
    case "model":
      return <ModelWindow source={route.source} />;
    case "complete":
      return <CompleteWindow id={route.id} />;
    case "details":
      return <DetailsWindow id={route.id} />;
    case "progress":
      return <DetailsWindow id={route.id} simple />;
    case "mini":
      return <MiniWindow />;
    case "dropzone":
      return <DropzoneWindow />;
  }
}

export function App() {
  const [route, setRoute] = useState(() => parseRoute(location.hash));
  const ready = useApp((s) => s.ready);
  const reduced = useApp((s) => s.settings?.appearance.motion);
  const zoom = clampZoom(useApp((s) => s.settings?.appearance.zoom ?? 1.0));
  const zoomHud = useUi((s) => s.zoomHud);
  // Set before the views render; changing the language remounts them in the new one.
  const lang = setLanguage(useApp((s) => s.settings?.general.language));

  useEffect(() => {
    const on = () => setRoute(parseRoute(location.hash));
    window.addEventListener("hashchange", on);
    void attempt(useApp.getState().init(), t("Prism could not start")).then(applyPreviewParams);
    return () => window.removeEventListener("hashchange", on);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.window = route.name;
  }, [route.name]);

  useEffect(() => {
    if (ready) void applyZoom(zoom);
  }, [ready, zoom]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const cur = clampZoom(useApp.getState().settings?.appearance.zoom ?? 1.0);
      let next: number | null = null;
      if (e.key === "=" || e.key === "+" || e.code === "NumpadAdd") next = stepZoom(cur, 1);
      else if (e.key === "-" || e.key === "_" || e.code === "NumpadSubtract") next = stepZoom(cur, -1);
      else if (e.key === "0" || e.code === "Numpad0") next = 1.0;
      if (next === null) return;
      e.preventDefault();
      void changeZoom(next, { showHud: route.name === "main" });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [route.name]);

  // The tray menu and notifications follow the language the main window uses.
  useEffect(() => {
    if (ready && route.name === "main") void api.setUiLanguage(lang).catch(() => {});
  }, [ready, route.name, lang]);

  return (
    <MotionConfig reducedMotion={reduced === "reduced" ? "always" : reduced === "full" ? "never" : "user"}>
      {ready && (
        <Suspense fallback={null}>
          <View key={lang} route={route} />
        </Suspense>
      )}
      <TooltipHost />
      <MenuHost />
      <ToastHost />
      <AnimatePresence>
        {zoomHud && (
          <motion.div
            key={zoomHud.tick}
            className="zoom-hud glass-strong tnum"
            role="status"
            aria-live="polite"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.12 }}
          >
            {zoomHud.label} · {formatZoom(zoomHud.scale)}
          </motion.div>
        )}
      </AnimatePresence>
    </MotionConfig>
  );
}
