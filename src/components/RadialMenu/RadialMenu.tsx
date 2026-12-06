import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Archive,
  Code2,
  BookOpen,
  FileText,
  Folder,
  Film,
  Image as ImageIcon,
  Layers,
  Lock,
  Minimize2,
  MoreHorizontal,
  Music,
  Scissors,
  Sparkles,
  Wrench,
  FileSpreadsheet,
  ArrowRightLeft,
} from "lucide-react";
import type {
  ConvertOptions,
  FileCategory,
  RadialMenuPayload,
} from "../../types/converter";
import {
  playDismissSound,
  playHoverTick,
  playOpenSound,
  playSelectSound,
} from "../../utils/sound";
import {
  localizeActionLabel,
  localizeHint,
  resolveLanguage,
  TEXTS,
} from "../../utils/i18n";
import {
  buildWheelSlices,
  CATEGORY_ACCENTS,
  CENTER,
  formatBytes,
  hitTestWheel,
  HUB_RADIUS,
  INNER_RADIUS,
  OUTER_RADIUS,
  VIEWPORT_SIZE,
  type WheelInnerSlice,
  type WheelSubSlice,
} from "./geometry";
import "./RadialMenu.css";

interface MouseUpPayload {
  cursorX: number;
  cursorY: number;
}

type HoverTarget =
  | { kind: "inner"; slice: WheelInnerSlice }
  | { kind: "sub"; subSlice: WheelSubSlice; parentSlice: WheelInnerSlice }
  | null;

function renderCategoryIcon(category: FileCategory, size = 20) {
  switch (category) {
    case "image":
      return <ImageIcon size={size} strokeWidth={1.9} />;
    case "video":
      return <Film size={size} strokeWidth={1.9} />;
    case "audio":
      return <Music size={size} strokeWidth={1.9} />;
    case "document":
      return <FileText size={size} strokeWidth={1.9} />;
    case "archive":
      return <Archive size={size} strokeWidth={1.9} />;
    case "data":
      return <Code2 size={size} strokeWidth={1.9} />;
    case "ebook":
      return <BookOpen size={size} strokeWidth={1.9} />;
    case "office":
      return <FileSpreadsheet size={size} strokeWidth={1.9} />;
    case "folder":
      return <Folder size={size} strokeWidth={1.9} />;
    case "mixed":
      return <Layers size={size} strokeWidth={1.9} />;
    default:
      return <Sparkles size={size} strokeWidth={1.9} />;
  }
}

function renderActionIcon(
  iconName: string,
  category: FileCategory,
  size = 17
) {
  const key = iconName.toLowerCase();
  if (key === "more" || key.includes("ellipsis")) {
    return <MoreHorizontal size={size} strokeWidth={2} />;
  }
  if (key.includes("compress") || key.includes("minimize") || key.includes("shrink")) {
    return <Minimize2 size={size} strokeWidth={1.9} />;
  }
  if (key.includes("split") || key.includes("cut") || key.includes("scissor")) {
    return <Scissors size={size} strokeWidth={1.9} />;
  }
  if (key.includes("archive") || key.includes("zip") || key.includes("extract")) {
    return <Archive size={size} strokeWidth={1.9} />;
  }
  if (key.includes("video") || key.includes("film") || key.includes("gif") || key.includes("codec")) {
    return <Film size={size} strokeWidth={1.9} />;
  }
  if (key.includes("audio") || key.includes("music") || key.includes("sound")) {
    return <Music size={size} strokeWidth={1.9} />;
  }
  if (key.includes("image") || key.includes("photo") || key.includes("picture")) {
    return <ImageIcon size={size} strokeWidth={1.9} />;
  }
  if (key.includes("pdf") || key.includes("doc") || key.includes("text") || key.includes("file")) {
    return <FileText size={size} strokeWidth={1.9} />;
  }
  if (key.includes("code") || key.includes("data") || key.includes("json")) {
    return <Code2 size={size} strokeWidth={1.9} />;
  }
  if (key.includes("book") || key.includes("epub")) {
    return <BookOpen size={size} strokeWidth={1.9} />;
  }
  if (key.includes("office") || key.includes("sheet")) {
    return <FileSpreadsheet size={size} strokeWidth={1.9} />;
  }
  if (key.includes("merge") || key.includes("layer")) {
    return <Layers size={size} strokeWidth={1.9} />;
  }
  if (key.includes("convert") || key.includes("swap")) {
    return <ArrowRightLeft size={size} strokeWidth={1.9} />;
  }
  return renderCategoryIcon(category, size);
}

function buildConvertOptions(
  actionId: string,
  targetExt?: string | null,
  extra?: Record<string, unknown> | null
): ConvertOptions {
  return {
    actionId,
    targetExt: targetExt ?? null,
    quality: typeof extra?.quality === "number" ? extra.quality : null,
    width: typeof extra?.width === "number" ? extra.width : null,
    height: typeof extra?.height === "number" ? extra.height : null,
    scale: typeof extra?.scale === "number" ? extra.scale : null,
    preset: typeof extra?.preset === "string" ? extra.preset : null,
    extra: extra ?? null,
  };
}

interface InstallNoticeInfo {
  title: string;
  message: string;
  url?: string;
  winget?: string;
}

const TOOL_DOWNLOAD_INFO: Array<{
  matchKeys: string[];
  name: string;
  url: string;
  winget: string;
}> = [
  {
    matchKeys: ["libreoffice", "ms office", "office", "soffice"],
    name: "LibreOffice",
    url: "https://www.libreoffice.org/download/download-libreoffice/",
    winget: "winget install TheDocumentFoundation.LibreOffice",
  },
  {
    matchKeys: ["ffmpeg", "ffprobe"],
    name: "FFmpeg",
    url: "https://www.gyan.dev/ffmpeg/builds/",
    winget: "winget install Gyan.FFmpeg",
  },
  {
    matchKeys: ["7z", "7-zip", "unrar", "rar"],
    name: "7-Zip",
    url: "https://www.7-zip.org/download.html",
    winget: "winget install 7zip.7zip",
  },
  {
    matchKeys: ["ghostscript", "gswin"],
    name: "Ghostscript",
    url: "https://www.ghostscript.com/releases/gsdnld.html",
    winget: "winget install ArtifexSoftware.Ghostscript",
  },
  {
    matchKeys: ["pandoc"],
    name: "Pandoc",
    url: "https://pandoc.org/installing.html",
    winget: "winget install JohnMacFarlane.Pandoc",
  },
  {
    matchKeys: ["calibre", "ebook-convert"],
    name: "Calibre",
    url: "https://calibre-ebook.com/download",
    winget: "winget install calibre.calibre",
  },
];

function lookupToolDownload(requiresTool?: string | null, hint?: string | null) {
  const hay = `${requiresTool ?? ""} ${hint ?? ""}`.toLowerCase();
  return TOOL_DOWNLOAD_INFO.find((entry) =>
    entry.matchKeys.some((k) => hay.includes(k))
  );
}

export interface RadialMenuProps {
  demoPayload?: RadialMenuPayload | null;
  demoHoverActionId?: string | null;
  demoHoverSubId?: string | null;
  onDemoSelect?: (
    converterId: string,
    actionId: string,
    targetExt?: string | null
  ) => void;
  onDemoDismiss?: () => void;
}

export function RadialMenu({
  demoPayload,
  demoHoverActionId,
  demoHoverSubId,
  onDemoSelect,
  onDemoDismiss,
}: RadialMenuProps = {}) {
  const isDemoMode = demoPayload !== undefined;
  const [payload, setPayload] = useState<RadialMenuPayload | null>(
    demoPayload ?? null
  );
  const [isOpen, setIsOpen] = useState(Boolean(demoPayload));
  const [hovered, setHovered] = useState<HoverTarget>(null);
  const [activeParentKey, setActiveParentKey] = useState<string | null>(null);
  const [pinnedParentKey, setPinnedParentKey] = useState<string | null>(null);
  const [installNotice, setInstallNotice] = useState<InstallNoticeInfo | null>(
    null
  );

  const openedAtRef = useRef<number>(0);
  const hoveredRef = useRef<HoverTarget>(null);
  const payloadRef = useRef<RadialMenuPayload | null>(null);
  const isTriggeringRef = useRef<boolean>(false);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const lang = resolveLanguage(payload?.language);
  const tr = TEXTS[lang];

  const slices = useMemo(() => {
    if (!payload) return [];
    const localizedActions = payload.actions.map((a) => ({
      ...a,
      label: localizeActionLabel(a.label, lang),
      hint: localizeHint(a.hint, a.requiresTool, lang),
      subActions: a.subActions.map((sa) => ({
        ...sa,
        label: localizeActionLabel(sa.label, lang),
        hint: localizeHint(sa.hint, sa.requiresTool, lang),
      })),
    }));
    return buildWheelSlices(localizedActions, payload.missingToolBehavior, lang);
  }, [payload, lang]);

  const activeParent = useMemo(() => {
    const key = pinnedParentKey ?? activeParentKey;
    if (!key) return null;
    return (
      slices.find((s) => s.key === key && s.subActions.length > 0) ?? null
    );
  }, [slices, activeParentKey, pinnedParentKey]);

  const slicesRef = useRef<WheelInnerSlice[]>(slices);
  const activeParentRef = useRef<WheelInnerSlice | null>(activeParent);

  useEffect(() => {
    hoveredRef.current = hovered;
  }, [hovered]);

  useEffect(() => {
    payloadRef.current = payload;
  }, [payload]);

  useEffect(() => {
    slicesRef.current = slices;
  }, [slices]);

  useEffect(() => {
    activeParentRef.current = activeParent;
  }, [activeParent]);

  const resetWheelState = useCallback(() => {
    setIsOpen(false);
    setHovered(null);
    setActiveParentKey(null);
    setPinnedParentKey(null);
    setInstallNotice(null);
    hoveredRef.current = null;
  }, []);

  const dismissMenu = useCallback(
    async (playCue = true) => {
      const current = payloadRef.current;
      if (playCue && current) {
        playDismissSound(current.soundEnabled);
      }
      resetWheelState();
      if (onDemoDismiss) {
        onDemoDismiss();
        return;
      }
      try {
        await invoke("dismiss_radial");
      } catch {
        // Ignore when previewed outside Tauri
      }
    },
    [resetWheelState, onDemoDismiss]
  );

  const executeConversion = useCallback(
    async (
      converterId: string,
      actionId: string,
      targetExt?: string | null,
      extra?: Record<string, unknown> | null
    ) => {
      const current = payloadRef.current;
      if (!current || isTriggeringRef.current) return;
      isTriggeringRef.current = true;
      playSelectSound(current.soundEnabled);

      const options = buildConvertOptions(actionId, targetExt, extra);
      resetWheelState();

      if (onDemoSelect) {
        onDemoSelect(converterId, actionId, targetExt);
        isTriggeringRef.current = false;
        return;
      }

      try {
        await invoke("start_conversion", {
          files: current.files,
          converterId,
          actionId,
          targetExt: targetExt ?? null,
          options,
        });
      } catch (err) {
        console.error("start_conversion failed:", err);
      } finally {
        isTriggeringRef.current = false;
        try {
          await invoke("dismiss_radial");
        } catch {
          // Ignore if already hidden
        }
      }
    },
    [resetWheelState, onDemoSelect]
  );

  const handleUnavailableClick = useCallback(
    (hint?: string | null, requiresTool?: string | null) => {
      const current = payloadRef.current;
      if (!current) return;
      const curLang = resolveLanguage(current.language);
      const curTr = TEXTS[curLang];
      const toolInfo = lookupToolDownload(requiresTool, hint);
      const toolName =
        toolInfo?.name ?? requiresTool ?? (curLang === "tr" ? "Gerekli araç" : "Required tool");
      setInstallNotice({
        title: curTr.installNotInstalled(toolName),
        message: hint ?? curTr.installDefaultMsg(toolName),
        url: toolInfo?.url,
        winget: toolInfo?.winget,
      });
    },
    []
  );

  useEffect(() => {
    if (!isDemoMode) return;
    isTriggeringRef.current = false;
    openedAtRef.current = Date.now();
    setPayload(demoPayload ?? null);
    setInstallNotice(null);
    setIsOpen(Boolean(demoPayload));
    if (!demoPayload) {
      setHovered(null);
      setActiveParentKey(null);
      setPinnedParentKey(null);
    }
  }, [isDemoMode, demoPayload]);

  useEffect(() => {
    if (!isDemoMode || !demoPayload) return;
    if (!demoHoverActionId) {
      setHovered(null);
      setActiveParentKey(null);
      setPinnedParentKey(null);
      return;
    }
    const parent = slices.find((s) => s.id === demoHoverActionId);
    if (!parent) return;
    if (parent.subActions.length > 0) {
      setActiveParentKey(parent.key);
      setPinnedParentKey(parent.key);
      if (demoHoverSubId) {
        const sub = parent.subActions.find((sa) => sa.id === demoHoverSubId);
        if (sub) {
          setHovered({ kind: "sub", subSlice: sub, parentSlice: parent });
          return;
        }
      }
    } else {
      setActiveParentKey(null);
      setPinnedParentKey(null);
    }
    setHovered({ kind: "inner", slice: parent });
  }, [isDemoMode, demoPayload, demoHoverActionId, demoHoverSubId, slices]);

  useEffect(() => {
    if (isDemoMode) return;
    let disposed = false;
    let unlistenOpen: (() => void) | undefined;
    let unlistenMouseUp: (() => void) | undefined;
    let unlistenDismiss: (() => void) | undefined;

    const setupListeners = async () => {
      const u1 = await listen<RadialMenuPayload>("radial://open", (event) => {
        const next = event.payload;
        isTriggeringRef.current = false;
        openedAtRef.current = Date.now();
        setPayload(next);
        setHovered(null);
        setActiveParentKey(null);
        setPinnedParentKey(null);
        setInstallNotice(null);
        setIsOpen(true);
        playOpenSound(next.soundEnabled);
      });
      if (disposed) {
        u1();
        return;
      }
      unlistenOpen = u1;

      const u3 = await listen("radial://dismiss", () => {
        resetWheelState();
      });
      if (disposed) {
        u3();
        return;
      }
      unlistenDismiss = u3;

      const u2 = await listen<MouseUpPayload>(
        "radial://mouse-up",
        (event) => {
          const current = payloadRef.current;
          if (!current) return;

          const elapsed = Date.now() - openedAtRef.current;
          if (elapsed <= 180) {
            // Short click -> keep wheel open for click-to-select
            return;
          }

          let target = hoveredRef.current;
          if (!target && event.payload) {
            const dpr = window.devicePixelRatio || 1;
            const rawDx = event.payload.cursorX - current.windowX;
            const rawDy = event.payload.cursorY - current.windowY;
            const localX =
              rawDx >= 0 && rawDx <= VIEWPORT_SIZE ? rawDx : rawDx / dpr;
            const localY =
              rawDy >= 0 && rawDy <= VIEWPORT_SIZE ? rawDy : rawDy / dpr;
            const hit = hitTestWheel(
              localX,
              localY,
              slicesRef.current,
              activeParentRef.current
            );
            if (hit.zone === "sub") {
              target = {
                kind: "sub",
                subSlice: hit.subSlice,
                parentSlice: hit.parentSlice,
              };
            } else if (hit.zone === "inner") {
              target = { kind: "inner", slice: hit.slice };
            }
          }

          if (!target) return;

          if (target.kind === "sub") {
            if (target.subSlice.available) {
              void executeConversion(
                target.subSlice.converterId,
                target.subSlice.actionId,
                target.subSlice.targetExt,
                target.subSlice.options
              );
            }
            return;
          }

          if (target.kind === "inner") {
            const { slice } = target;
            if (!slice.available) return;
            // Actionable on drag-and-release if leaf or has direct targetExt
            if (slice.subActions.length === 0 || Boolean(slice.targetExt)) {
              void executeConversion(
                slice.converterId,
                slice.id,
                slice.targetExt,
                null
              );
            }
          }
        }
      );
      if (disposed) {
        u2();
        return;
      }
      unlistenMouseUp = u2;
    };

    void setupListeners();

    return () => {
      disposed = true;
      unlistenOpen?.();
      unlistenMouseUp?.();
      unlistenDismiss?.();
    };
  }, [executeConversion, isDemoMode, resetWheelState]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void dismissMenu(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [dismissMenu]);

  const toLocalCoords = (e: React.PointerEvent<SVGSVGElement>) => {
    const svg = svgRef.current;
    if (!svg) return { x: CENTER, y: CENTER };
    const rect = svg.getBoundingClientRect();
    const scaleX = VIEWPORT_SIZE / (rect.width || VIEWPORT_SIZE);
    const scaleY = VIEWPORT_SIZE / (rect.height || VIEWPORT_SIZE);
    return {
      x: (e.clientX - rect.left) * scaleX,
      y: (e.clientY - rect.top) * scaleY,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!payload) return;
    const { x, y } = toLocalCoords(e);
    const hit = hitTestWheel(x, y, slices, activeParent);

    if (hit.zone === "inner") {
      const nextSlice = hit.slice;
      const prevKey =
        hovered?.kind === "inner" ? hovered.slice.key : undefined;
      if (prevKey !== nextSlice.key) {
        playHoverTick(payload.soundEnabled);
        setHovered({ kind: "inner", slice: nextSlice });
        setInstallNotice(null);
      }
      if (!pinnedParentKey) {
        if (nextSlice.subActions.length > 0) {
          setActiveParentKey(nextSlice.key);
        } else {
          setActiveParentKey(null);
        }
      }
    } else if (hit.zone === "sub") {
      const nextSub = hit.subSlice;
      const prevKey =
        hovered?.kind === "sub" ? hovered.subSlice.key : undefined;
      if (prevKey !== nextSub.key) {
        playHoverTick(payload.soundEnabled);
        setHovered({
          kind: "sub",
          subSlice: nextSub,
          parentSlice: hit.parentSlice,
        });
        setInstallNotice(null);
      }
    } else if (hit.zone === "hub") {
      if (hovered !== null) setHovered(null);
    } else if (hit.zone === "backdrop") {
      if (hovered !== null) setHovered(null);
      if (!pinnedParentKey && activeParentKey !== null) {
        setActiveParentKey(null);
      }
    }
  };

  const handleSvgClick = (e: React.MouseEvent<SVGSVGElement>) => {
    if (!payload) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / (rect.width || VIEWPORT_SIZE)) * VIEWPORT_SIZE;
    const y = ((e.clientY - rect.top) / (rect.height || VIEWPORT_SIZE)) * VIEWPORT_SIZE;
    const hit = hitTestWheel(x, y, slices, activeParent);

    if (hit.zone === "hub" || hit.zone === "backdrop") {
      void dismissMenu(true);
      return;
    }

    if (hit.zone === "inner") {
      const { slice } = hit;
      if (!slice.available) {
        handleUnavailableClick(slice.hint, slice.requiresTool);
        return;
      }
      if (slice.subActions.length === 0) {
        void executeConversion(slice.converterId, slice.id, slice.targetExt, null);
        return;
      }
      // Has sub-actions: toggle pinned sub-arc ring, or trigger direct target if already pinned
      if (pinnedParentKey === slice.key) {
        if (slice.targetExt) {
          void executeConversion(slice.converterId, slice.id, slice.targetExt, null);
        } else {
          setPinnedParentKey(null);
        }
      } else {
        setPinnedParentKey(slice.key);
        setActiveParentKey(slice.key);
      }
      return;
    }

    if (hit.zone === "sub") {
      const { subSlice } = hit;
      if (!subSlice.available) {
        handleUnavailableClick(subSlice.hint, subSlice.requiresTool);
        return;
      }
      void executeConversion(
        subSlice.converterId,
        subSlice.actionId,
        subSlice.targetExt,
        subSlice.options
      );
    }
  };

  if (!payload || !isOpen) {
    return null;
  }

  const accent = CATEGORY_ACCENTS[payload.category] ?? "#38BDF8";
  const fileCount = payload.files.length;
  const defaultTitle =
    fileCount > 1 ? tr.filesCount(fileCount) : payload.displayName;
  const defaultSubtitle = formatBytes(payload.totalSizeBytes);

  // Center Hub dynamic preview
  let hubTitle = defaultTitle;
  let hubBadge: string | null = defaultSubtitle;
  let hubHint: string | null = installNotice?.message ?? null;
  let hubUnavailable = Boolean(installNotice);

  if (hovered?.kind === "inner") {
    const s = hovered.slice;
    hubTitle = s.label;
    hubBadge = s.targetExt
      ? `.${s.targetExt.replace(/^\./, "").toUpperCase()}`
      : s.subActions.length > 0
        ? tr.optionsCount(s.subActions.length)
        : null;
    if (!s.available) {
      hubUnavailable = true;
      hubHint = s.hint ?? localizeHint(null, s.requiresTool, lang);
    }
  } else if (hovered?.kind === "sub") {
    const sub = hovered.subSlice;
    hubTitle = sub.label;
    hubBadge = sub.targetExt
      ? `.${sub.targetExt.replace(/^\./, "").toUpperCase()}`
      : null;
    if (!sub.available) {
      hubUnavailable = true;
      hubHint = sub.hint ?? localizeHint(null, sub.requiresTool, lang);
    }
  }

  return (
    <div
      className="radial-root"
      data-theme={payload.theme}
      style={{ "--wheel-accent": accent } as React.CSSProperties}
    >
      <svg
        ref={svgRef}
        className="radial-svg"
        viewBox={`0 0 ${VIEWPORT_SIZE} ${VIEWPORT_SIZE}`}
        width={VIEWPORT_SIZE}
        height={VIEWPORT_SIZE}
        onPointerMove={handlePointerMove}
        onPointerLeave={() => {
          setHovered(null);
          if (!pinnedParentKey) setActiveParentKey(null);
        }}
        onClick={handleSvgClick}
      >
        <defs>
          <filter id="wheel-glow" x="-25%" y="-25%" width="150%" height="150%">
            <feDropShadow
              dx="0"
              dy="8"
              stdDeviation="10"
              floodColor="rgba(0,0,0,0.58)"
            />
          </filter>
          <radialGradient id="hub-radial-sheen" cx="50%" cy="22%" r="76%">
            <stop offset="0%" stopColor="rgba(255,255,255,0.3)" />
            <stop offset="100%" stopColor="rgba(255,255,255,0.0)" />
          </radialGradient>
          <linearGradient id="glass-specular-sheen" x1="0%" y1="0%" x2="0%" y2="100%">
            <stop offset="0%" stopColor="rgba(255,255,255,0.32)" />
            <stop offset="35%" stopColor="rgba(255,255,255,0.08)" />
            <stop offset="75%" stopColor="rgba(255,255,255,0.0)" />
            <stop offset="100%" stopColor="rgba(255,255,255,0.12)" />
          </linearGradient>
        </defs>

        {/* Subtle decorative outer orbit track */}
        <circle
          cx={CENTER}
          cy={CENTER}
          r={(INNER_RADIUS + OUTER_RADIUS) / 2}
          className="radial-orbit-guide"
        />

        {/* Inner Ring Slices */}
        <g className="radial-inner-ring" filter="url(#wheel-glow)">
          {slices.map((slice, idx) => {
            const isHovered =
              hovered?.kind === "inner" && hovered.slice.key === slice.key;
            const isParentActive = activeParent?.key === slice.key;
            const sliceAccent =
              CATEGORY_ACCENTS[slice.category] ?? accent;
            const chevronDeg = (slice.midAngle * 180) / Math.PI;

            return (
              <g
                key={slice.key}
                className={[
                  "radial-slice",
                  isHovered ? "is-hovered" : "",
                  isParentActive ? "is-active-parent" : "",
                  !slice.available ? "is-disabled" : "",
                ]
                  .filter(Boolean)
                  .join(" ")}
                style={
                  {
                    "--slice-accent": sliceAccent,
                    animationDelay: `${idx * 18}ms`,
                  } as React.CSSProperties
                }
              >
                <path d={slice.path} className="radial-slice-bg" />
                <path
                  d={slice.path}
                  fill="url(#glass-specular-sheen)"
                  pointerEvents="none"
                />
                <path d={slice.path} className="radial-slice-border" />

                <foreignObject
                  x={slice.labelX - 36}
                  y={slice.labelY - 24}
                  width={72}
                  height={48}
                  className="radial-slice-fo"
                >
                  <div className="radial-slice-content">
                    <span className="radial-slice-icon">
                      {renderActionIcon(slice.icon, slice.category, 16)}
                    </span>
                    <span className="radial-slice-label">{slice.label}</span>
                  </div>
                </foreignObject>

                {slice.subActions.length > 0 && (
                  <g
                    transform={`translate(${slice.chevronX}, ${slice.chevronY}) rotate(${chevronDeg})`}
                    className="radial-chevron"
                  >
                    <path d="M -2.5 -4 L 2 0 L -2.5 4" />
                  </g>
                )}

                {!slice.available && (
                  <foreignObject
                    x={slice.labelX + 14}
                    y={slice.labelY - 22}
                    width={16}
                    height={16}
                    className="radial-slice-fo"
                  >
                    <div className="radial-lock-badge" title={slice.hint ?? ""}>
                      {payload.missingToolBehavior === "promptInstall" ? (
                        <Wrench size={10} />
                      ) : (
                        <Lock size={10} />
                      )}
                    </div>
                  </foreignObject>
                )}
              </g>
            );
          })}
        </g>

        {/* Outer Sub-Arc Ring */}
        {activeParent && activeParent.subActions.length > 0 && (
          <g
            key={activeParent.key}
            className="radial-sub-ring"
            filter="url(#wheel-glow)"
          >
            {activeParent.subActions.map((sub, idx) => {
              const isSubHovered =
                hovered?.kind === "sub" && hovered.subSlice.key === sub.key;
              return (
                <g
                  key={sub.key}
                  className={[
                    "radial-sub-slice",
                    isSubHovered ? "is-hovered" : "",
                    !sub.available ? "is-disabled" : "",
                  ]
                    .filter(Boolean)
                    .join(" ")}
                  style={
                    {
                      "--slice-accent":
                        CATEGORY_ACCENTS[activeParent.category] ?? accent,
                      animationDelay: `${idx * 22}ms`,
                    } as React.CSSProperties
                  }
                >
                  <path d={sub.path} className="radial-sub-bg" />
                  <path
                    d={sub.path}
                    fill="url(#glass-specular-sheen)"
                    pointerEvents="none"
                  />
                  <path d={sub.path} className="radial-sub-border" />
                  <foreignObject
                    x={sub.labelX - 38}
                    y={sub.labelY - 20}
                    width={76}
                    height={40}
                    className="radial-slice-fo"
                  >
                    <div className="radial-sub-content">
                      <span className="radial-sub-label">{sub.label}</span>
                      {sub.targetExt && (
                        <span className="radial-sub-ext">
                          .{sub.targetExt.replace(/^\./, "").toUpperCase()}
                        </span>
                      )}
                    </div>
                  </foreignObject>
                  {!sub.available && (
                    <foreignObject
                      x={sub.labelX + 16}
                      y={sub.labelY - 18}
                      width={15}
                      height={15}
                      className="radial-slice-fo"
                    >
                      <div className="radial-lock-badge">
                        <Lock size={9} />
                      </div>
                    </foreignObject>
                  )}
                </g>
              );
            })}
          </g>
        )}

        {/* Center Hub */}
        <g className="radial-hub" filter="url(#wheel-glow)">
          <circle
            cx={CENTER}
            cy={CENTER}
            r={HUB_RADIUS}
            className="radial-hub-bg"
          />
          <circle
            cx={CENTER}
            cy={CENTER}
            r={HUB_RADIUS}
            fill="url(#hub-radial-sheen)"
            pointerEvents="none"
          />
          <circle
            cx={CENTER}
            cy={CENTER}
            r={HUB_RADIUS}
            className="radial-hub-ring"
          />

          <foreignObject
            x={CENTER - HUB_RADIUS + 6}
            y={CENTER - HUB_RADIUS + 6}
            width={(HUB_RADIUS - 6) * 2}
            height={(HUB_RADIUS - 6) * 2}
            className="radial-slice-fo"
          >
            <div className="radial-hub-content">
              {!hovered && !installNotice ? (
                <>
                  <div className="radial-hub-icon">
                    {renderCategoryIcon(payload.category, 20)}
                  </div>
                  <div className="radial-hub-title" title={defaultTitle}>
                    {hubTitle}
                  </div>
                  {hubBadge && (
                    <div className="radial-hub-meta">{hubBadge}</div>
                  )}
                </>
              ) : (
                <>
                  <div
                    className={`radial-hub-title ${hubUnavailable ? "is-warn" : "is-preview"}`}
                  >
                    {hubTitle}
                  </div>
                  {hubBadge && (
                    <div className="radial-hub-pill">{hubBadge}</div>
                  )}
                  {hubHint && <div className="radial-hub-hint">{hubHint}</div>}
                </>
              )}
            </div>
          </foreignObject>
        </g>
      </svg>

      {installNotice && (
        <div
          className="radial-install-toast"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="radial-install-head">
            <span className="radial-install-title">{installNotice.title}</span>
            <button
              type="button"
              className="radial-install-close"
              onClick={() => setInstallNotice(null)}
              aria-label={tr.closeLabel}
            >
              ×
            </button>
          </div>
          <div className="radial-install-msg">{installNotice.message}</div>
          <div className="radial-install-actions">
            {installNotice.winget && (
              <code className="radial-install-cmd">{installNotice.winget}</code>
            )}
            {installNotice.url && (
              <button
                type="button"
                className="radial-install-btn"
                onClick={() => {
                  const targetUrl = installNotice.url;
                  if (!targetUrl) return;
                  void invoke("open_external_url", { url: targetUrl }).catch(
                    () => window.open(targetUrl, "_blank")
                  );
                }}
              >
                {tr.openDownloadPage}
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export default RadialMenu;
