import { useEffect, useMemo, useRef, useState } from "react";
import { TextField } from "../components/Controls";
import { LogoMark } from "../components/LogoMark";
import { WindowFrame } from "../components/WindowFrame";
import { Icon } from "../design/icons";
import { actions } from "../lib/actions";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { dedupeUrls, extractUrls, isTorrentLink, looksLikeUrl } from "../lib/present";
import { hexEncode } from "../lib/route";
import { isSinglePostMediaUrl } from "../lib/socialPost";
import { readClipboardText, win } from "../lib/win";

export default function AddUrlWindow() {
  const [url, setUrl] = useState("");
  const [auth, setAuth] = useState(false);
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    void readClipboardText().then((text) => {
      const v = text.trim();
      if (!v) return;
      if (looksLikeUrl(v)) {
        setUrl((cur) => cur || v);
        return;
      }
      const lines = v.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
      if (lines.length >= 2 && lines.every((l) => looksLikeUrl(l))) {
        setUrl((cur) => cur || lines.join("\n"));
      }
    });
  }, []);

  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(112, Math.max(44, el.scrollHeight))}px`;
  }, [url]);

  const extracted = useMemo(() => extractUrls(url, false), [url]);
  const parsed = useMemo(() => dedupeUrls(extracted), [extracted]);
  const multi = parsed.unique.length > 1 || (extracted.length > 1 && parsed.duplicatesRemoved > 0);
  const single = (parsed.unique[0] ?? url).trim();

  // A Hugging Face model's name ("Qwen/Qwen3-8B") opens the model window.
  const model = !multi && /^(datasets\/)?[A-Za-z0-9][\w-]*\/[\w.-]+$/.test(single);
  const valid = multi ? parsed.unique.length > 0 : model || looksLikeUrl(single) || /^ftps?:\/\//i.test(single);
  const torrent = !multi && isTorrentLink(single);

  const multiHint = useMemo(() => {
    if (!multi) return "";
    const parts: string[] = [];
    if (parsed.yt.length > 0 && parsed.other.length === 0) {
      parts.push(t("{count} YouTube videos detected", { count: parsed.yt.length }));
    } else if (parsed.yt.length > 0 && parsed.other.length > 0) {
      parts.push(t("{yt} YouTube + {other} file links detected", { yt: parsed.yt.length, other: parsed.other.length }));
    } else {
      parts.push(t("{count} links detected — opens Batch download", { count: parsed.other.length }));
    }
    if (parsed.duplicatesRemoved > 0) {
      parts.push(t("{count} duplicate removed", { count: parsed.duplicatesRemoved }));
    }
    if (url.includes("\n")) {
      parts.push(t("Press Ctrl+Enter to continue"));
    }
    return parts.join(" · ");
  }, [multi, parsed, url]);

  const submit = async () => {
    if (!valid || busy) return;
    setBusy(true);
    setError("");
    try {
      if (multi) {
        const ok = await actions.openUrls(extracted);
        if (!ok) {
          setError(t("Could not add the links"));
          return;
        }
      } else if (model) await api.openWindow("model", hexEncode(single));
      else if (torrent) await api.openWindow("torrent", hexEncode(single));
      else if (isSinglePostMediaUrl(single)) await api.openVideoUrl(single);
      else await api.addUrl({ url: single, username: auth ? user : undefined, password: auth ? pass : undefined });
      await win.close();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <WindowFrame kind="addurl" title={t("Add URL")} icon={<LogoMark size={18} glass="indigo" />} className="addurl">
      <div className="wbody">
        <div className="field">
          <span className="field__label">{t("Address")}</span>
          <textarea
            ref={inputRef}
            className={`textarea t-mono addurl__input${error ? " input--invalid" : ""}`}
            rows={2}
            value={url}
            aria-label={t("Download address")}
            placeholder={t("Paste one or more links (YouTube supported)")}
            autoFocus
            spellCheck={false}
            onChange={(e) => {
              setUrl(e.target.value);
              setError("");
            }}
            onKeyDown={(e) => {
              if (e.key !== "Enter") return;
              if (!url.includes("\n") && !e.shiftKey) {
                e.preventDefault();
                void submit();
              } else if (url.includes("\n") && (e.ctrlKey || e.metaKey)) {
                e.preventDefault();
                void submit();
              }
            }}
          />
          <span className={`field__hint${error ? " text-danger" : ""}`} aria-live="polite">
            {error || (multi ? multiHint : torrent ? t("Torrent — you will choose the files next.") : t("ZeluxDL checks the address and shows the Download File dialog."))}
          </span>
        </div>
        {!multi && (
          <>
            <button type="button" className="disclose" aria-expanded={auth} onClick={() => setAuth(!auth)}>
              <Icon name={auth ? "chevron-down" : "chevron-right"} size={12} strokeWidth={2.2} /> {t("Use a user name and password")}
            </button>
            {auth && (
              <div className="row2">
                <TextField value={user} onChange={setUser} label={t("User name")} placeholder={t("User name")} icon="user" />
                <TextField value={pass} onChange={setPass} label={t("Password")} placeholder={t("Password")} type="password" icon="key" onEnter={submit} />
              </div>
            )}
          </>
        )}
      </div>
      <footer className="dialog__footer">
        <span className="spacer" />
        <button type="button" className="btn btn--ghost" onClick={() => void win.close()}>
          {t("Cancel")}
        </button>
        <button type="button" className="btn btn--primary" disabled={!valid || busy} onClick={submit}>
          {busy ? t("Checking…") : t("Continue")}
        </button>
      </footer>
    </WindowFrame>
  );
}
