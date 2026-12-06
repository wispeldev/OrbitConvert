import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Check, FolderOpen, X, AlertCircle } from "lucide-react";
import type {
  AppConfig,
  ProgressUpdate,
  ThemeId,
} from "../../types/converter";
import {
  formatStatusBadge,
  localizeActionLabel,
  resolveLanguage,
  TEXTS,
} from "../../utils/i18n";
import "./ProgressCapsule.css";

function basename(filePath: string): string {
  const parts = filePath.split(/[/\\]/);
  return parts[parts.length - 1] || filePath;
}

const RING_SIZE = 54;
const RING_STROKE = 4;
const RING_RADIUS = (RING_SIZE - RING_STROKE) / 2;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

export interface ProgressCapsuleProps {
  demoProgress?: ProgressUpdate | null;
  demoTheme?: ThemeId;
  onDemoReveal?: (path: string) => void;
  onDemoClose?: () => void;
}

export function ProgressCapsule({
  demoProgress,
  demoTheme,
  onDemoReveal,
  onDemoClose,
}: ProgressCapsuleProps = {}) {
  const isDemoMode = demoProgress !== undefined;
  const [progress, setProgress] = useState<ProgressUpdate | null>(
    demoProgress ?? null
  );
  const [theme, setTheme] = useState<ThemeId>(demoTheme ?? "liquidGlass");
  const [languagePref, setLanguagePref] = useState<string>("auto");
  const [isHovered, setIsHovered] = useState(false);

  const remainingMsRef = useRef<number>(5000);
  const lastTickRef = useRef<number | null>(null);

  const dismissCapsule = useCallback(async () => {
    if (onDemoClose) {
      onDemoClose();
      return;
    }
    try {
      await invoke("hide_progress_capsule");
    } catch {
      // Ignore outside Tauri
    }
  }, [onDemoClose]);

  useEffect(() => {
    if (!isDemoMode) return;
    setProgress(demoProgress ?? null);
    if (demoTheme) setTheme(demoTheme);
  }, [isDemoMode, demoProgress, demoTheme]);

  useEffect(() => {
    if (isDemoMode) return;
    invoke<AppConfig>("get_config")
      .then((cfg) => {
        if (cfg?.theme) setTheme(cfg.theme);
        if (cfg?.language) setLanguagePref(cfg.language);
      })
      .catch(() => {});

    let disposed = false;
    let unlistenProgress: (() => void) | undefined;
    let unlistenTheme: (() => void) | undefined;

    const attach = async () => {
      const u1 = await listen<ProgressUpdate>(
        "conversion://progress",
        (event) => {
          const next = event.payload;
          setProgress(next);
          if (next.status === "completed") {
            remainingMsRef.current = 5000;
            lastTickRef.current = Date.now();
          }
        }
      );
      if (disposed) {
        u1();
        return;
      }
      unlistenProgress = u1;

      const u2 = await listen<AppConfig>("config://updated", (event) => {
        if (event.payload?.theme) {
          setTheme(event.payload.theme);
        }
        if (event.payload?.language) {
          setLanguagePref(event.payload.language);
        }
      });
      if (disposed) {
        u2();
        return;
      }
      unlistenTheme = u2;
    };

    void attach();

    return () => {
      disposed = true;
      unlistenProgress?.();
      unlistenTheme?.();
    };
  }, [isDemoMode]);

  // Auto-dismiss 5s after completion, paused while hovered
  useEffect(() => {
    if (isDemoMode) return;
    if (!progress || progress.status !== "completed") return;
    if (isHovered) {
      lastTickRef.current = null;
      return;
    }

    lastTickRef.current = Date.now();
    const interval = window.setInterval(() => {
      const now = Date.now();
      const prev = lastTickRef.current ?? now;
      lastTickRef.current = now;
      remainingMsRef.current -= now - prev;
      if (remainingMsRef.current <= 0) {
        window.clearInterval(interval);
        void dismissCapsule();
      }
    }, 150);

    return () => window.clearInterval(interval);
  }, [progress, isHovered, dismissCapsule, isDemoMode]);

  const handleReveal = async () => {
    const targetPath = progress?.outputPath || progress?.sourcePath;
    if (!targetPath) return;
    if (onDemoReveal) {
      onDemoReveal(targetPath);
      return;
    }
    try {
      await invoke("reveal_in_explorer", { path: targetPath });
    } catch (err) {
      console.error("reveal_in_explorer failed:", err);
    }
  };

  if (!progress) {
    return null;
  }

  const clampedPercent = Math.max(
    0,
    Math.min(
      100,
      progress.status === "completed" ? 100 : Math.round(progress.percent)
    )
  );
  const dashOffset =
    RING_CIRCUMFERENCE - (clampedPercent / 100) * RING_CIRCUMFERENCE;
  const fileName = basename(progress.sourcePath);
  const multiLabel =
    progress.totalFiles > 1
      ? `${progress.fileIndex + 1}/${progress.totalFiles}`
      : null;

  const lang = resolveLanguage(languagePref);
  const tr = TEXTS[lang];
  const localizedAction = localizeActionLabel(progress.actionLabel, lang);

  return (
    <div
      className="capsule-shell"
      data-theme={theme}
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
    >
      <div className={`capsule-card is-${progress.status}`}>
        <div className="capsule-ring-wrap">
          <svg
            className="capsule-ring-svg"
            width={RING_SIZE}
            height={RING_SIZE}
            viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`}
          >
            <circle
              className="capsule-ring-track"
              cx={RING_SIZE / 2}
              cy={RING_SIZE / 2}
              r={RING_RADIUS}
              strokeWidth={RING_STROKE}
            />
            <circle
              className="capsule-ring-fill"
              cx={RING_SIZE / 2}
              cy={RING_SIZE / 2}
              r={RING_RADIUS}
              strokeWidth={RING_STROKE}
              strokeDasharray={RING_CIRCUMFERENCE}
              strokeDashoffset={dashOffset}
              transform={`rotate(-90 ${RING_SIZE / 2} ${RING_SIZE / 2})`}
            />
          </svg>
          <div className="capsule-ring-center">
            {progress.status === "completed" ? (
              <Check size={18} strokeWidth={2.6} className="capsule-icon-done" />
            ) : progress.status === "failed" ? (
              <AlertCircle
                size={18}
                strokeWidth={2.3}
                className="capsule-icon-fail"
              />
            ) : (
              <span className="capsule-pct">{clampedPercent}%</span>
            )}
          </div>
        </div>

        <div className="capsule-body">
          <div className="capsule-top-row">
            <span className="capsule-filename" title={progress.sourcePath}>
              {fileName}
            </span>
            <span className={`capsule-badge is-${progress.status}`}>
              {formatStatusBadge(progress.status, lang)}
            </span>
          </div>

          <div className="capsule-sub-row">
            <span className="capsule-action" title={localizedAction}>
              {localizedAction}
            </span>
            {multiLabel && <span className="capsule-multi">{multiLabel}</span>}
          </div>

          {progress.status === "completed" ? (
            <div className="capsule-actions-row">
              <button
                type="button"
                className="capsule-reveal-btn"
                onClick={handleReveal}
              >
                <FolderOpen size={13} />
                <span>{tr.revealFolder}</span>
              </button>
            </div>
          ) : progress.status === "failed" && progress.message ? (
            <div className="capsule-error-msg" title={progress.message}>
              {progress.message}
            </div>
          ) : (
            <div className="capsule-elapsed">
              {(progress.elapsedMs / 1000).toFixed(1)}s
            </div>
          )}
        </div>

        <button
          type="button"
          className="capsule-close-btn"
          aria-label={tr.closeLabel}
          onClick={() => void dismissCapsule()}
        >
          <X size={14} />
        </button>
      </div>
    </div>
  );
}

export default ProgressCapsule;
