import { useEffect, useState } from "react";
import {
  Archive,
  BookOpen,
  Code2,
  FileSpreadsheet,
  FileText,
  Film,
  Folder,
  Image as ImageIcon,
  Music,
  Sparkles,
} from "lucide-react";
import type { FileCategory, ProgressUpdate } from "../../types/converter";
import { ProgressCapsule } from "../ProgressCapsule/ProgressCapsule";
import { RadialMenu } from "../RadialMenu/RadialMenu";
import { CATEGORY_ACCENTS } from "../RadialMenu/geometry";
import {
  DEMO_INITIAL_LIST_IDS,
  getShowcaseItems,
  type ShowcaseFileItem,
  type ShowcaseLang,
} from "./showcaseData";
import "./ShowcaseStage.css";

interface ExplorerRow extends ShowcaseFileItem {
  highlight?: boolean;
}

declare global {
  interface Window {
    __showcase?: {
      openFile: (id: string) => void;
      hoverInner: (actionId: string | null) => void;
      hoverSub: (actionId: string, subId: string | null) => void;
      dismiss: () => void;
      setCursor: (x: number, y: number, clicking?: boolean) => void;
      setKeyHint: (visible: boolean, label?: string) => void;
      setProgress: (update: ProgressUpdate | null) => void;
      addConvertedFile: (item: ExplorerRow) => void;
      setSelectedId: (id: string | null) => void;
      setCaption: (title: string, subtitle?: string) => void;
    };
  }
}

function renderRowIcon(category: FileCategory) {
  const color = CATEGORY_ACCENTS[category] ?? "#94A3B8";
  const props = { size: 18, strokeWidth: 1.9, style: { color } };
  switch (category) {
    case "image":
      return <ImageIcon {...props} />;
    case "video":
      return <Film {...props} />;
    case "audio":
      return <Music {...props} />;
    case "document":
      return <FileText {...props} />;
    case "archive":
      return <Archive {...props} />;
    case "data":
      return <Code2 {...props} />;
    case "ebook":
      return <BookOpen {...props} />;
    case "office":
      return <FileSpreadsheet {...props} />;
    case "folder":
      return <Folder {...props} />;
    default:
      return <Sparkles {...props} />;
  }
}

export function ShowcaseStage({ mode }: { mode: "card" | "demo" }) {
  const params = new URLSearchParams(window.location.search);
  const cardType = params.get("type") || "image";
  const lang: ShowcaseLang = params.get("lang") === "tr" ? "tr" : "en";
  const items = getShowcaseItems(lang);

  if (mode === "card") {
    const item = items[cardType] ?? items.image;
    const accent = CATEGORY_ACCENTS[item.category] ?? "#38BDF8";
    return (
      <div
        className="showcase-card-stage"
        style={{ "--card-accent": accent } as React.CSSProperties}
      >
        <div className="showcase-card-glow" />
        <div className="showcase-card-header">
          <div className="showcase-card-badge">
            <span className="showcase-card-dot" />
            <span>{item.badgeTitle}</span>
          </div>
          <span className="showcase-card-sub">{item.badgeSubtitle}</span>
        </div>
        <div className="showcase-card-wheel">
          <RadialMenu
            demoPayload={item.payload}
            demoHoverActionId={item.defaultHoverActionId ?? null}
            demoHoverSubId={item.defaultHoverSubId ?? null}
          />
        </div>
      </div>
    );
  }

  return <DemoVideoStage lang={lang} />;
}

function DemoVideoStage({ lang }: { lang: ShowcaseLang }) {
  const items = getShowcaseItems(lang);
  const isTr = lang === "tr";

  const [rows, setRows] = useState<ExplorerRow[]>(() =>
    DEMO_INITIAL_LIST_IDS.map((id) => items[id])
  );
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [activeItem, setActiveItem] = useState<ShowcaseFileItem | null>(null);
  const [hoverActionId, setHoverActionId] = useState<string | null>(null);
  const [hoverSubId, setHoverSubId] = useState<string | null>(null);
  const [radialPos, setRadialPos] = useState<{ x: number; y: number }>({
    x: 680,
    y: 420,
  });
  const [cursor, setCursor] = useState<{
    x: number;
    y: number;
    clicking: boolean;
  }>({ x: 960, y: 540, clicking: false });
  const [keyHint, setKeyHint] = useState<{
    visible: boolean;
    label: string;
  }>({
    visible: false,
    label: isTr ? "CTRL + SHIFT + Sol Tık" : "CTRL + SHIFT + Left Click",
  });
  const [progress, setProgress] = useState<ProgressUpdate | null>(null);
  const [caption, setCaption] = useState<{ title: string; subtitle: string }>({
    title: isTr
      ? "OrbitConvert • Windows Radyal Dönüştürücü"
      : "OrbitConvert • Windows Radial File Converter",
    subtitle: isTr
      ? "Herhangi bir dosyaya CTRL + SHIFT + Sol Tık"
      : "CTRL + SHIFT + Left Click on any file or folder",
  });

  useEffect(() => {
    window.__showcase = {
      openFile: (id: string) => {
        const found = items[id];
        if (!found) return;
        setSelectedId(id);
        setHoverActionId(null);
        setHoverSubId(null);
        const rowIdx = DEMO_INITIAL_LIST_IDS.indexOf(id);
        const targetY = Math.max(
          300,
          Math.min(760, 292 + Math.max(0, rowIdx) * 44)
        );
        setRadialPos({ x: 650, y: targetY });
        setActiveItem(found);
      },
      hoverInner: (actionId: string | null) => {
        setHoverActionId(actionId);
        setHoverSubId(null);
      },
      hoverSub: (actionId: string, subId: string | null) => {
        setHoverActionId(actionId);
        setHoverSubId(subId);
      },
      dismiss: () => {
        setActiveItem(null);
        setHoverActionId(null);
        setHoverSubId(null);
      },
      setCursor: (x: number, y: number, clicking = false) => {
        setCursor({ x, y, clicking });
      },
      setKeyHint: (
        visible: boolean,
        label = isTr ? "CTRL + SHIFT + Sol Tık" : "CTRL + SHIFT + Left Click"
      ) => {
        setKeyHint({ visible, label });
      },
      setProgress: (update: ProgressUpdate | null) => {
        setProgress(update);
      },
      addConvertedFile: (newRow: ExplorerRow) => {
        setRows((prev) => {
          if (prev.some((r) => r.id === newRow.id)) return prev;
          const idx = prev.findIndex(
            (r) => r.fileName.split(".")[0] === newRow.fileName.split(".")[0]
          );
          if (idx >= 0) {
            const next = [...prev];
            next.splice(idx + 1, 0, { ...newRow, isNew: true, highlight: true });
            return next;
          }
          return [...prev, { ...newRow, isNew: true, highlight: true }];
        });
      },
      setSelectedId: (id: string | null) => setSelectedId(id),
      setCaption: (title: string, subtitle = "") =>
        setCaption({ title, subtitle }),
    };
    return () => {
      delete window.__showcase;
    };
  }, [items, isTr]);

  return (
    <div className="demo-desktop">
      <div className="demo-wallpaper-glow" />

      <div className="demo-top-hud">
        <div className="demo-top-brand">
          <span className="demo-brand-orb" />
          <span>{caption.title}</span>
        </div>
        {caption.subtitle && (
          <div className="demo-top-sub">{caption.subtitle}</div>
        )}
      </div>

      <div className="demo-explorer">
        <div className="explorer-titlebar">
          <div className="explorer-tab">
            <Folder size={14} style={{ color: "#FBBF24" }} />
            <span>showcase \ files</span>
          </div>
          <div className="explorer-controls">
            <span />
            <span />
            <span />
          </div>
        </div>

        <div className="explorer-toolbar">
          <div className="explorer-address">
            <span>C:\OrbitConvert\showcase\files</span>
          </div>
          <div className="explorer-pill">
            <span>
              {isTr ? "CTRL + SHIFT + Sol Tık" : "CTRL + SHIFT + Left Click"}
            </span>
          </div>
        </div>

        <div className="explorer-columns">
          <span>{isTr ? "Ad" : "Name"}</span>
          <span>{isTr ? "Tür" : "Type"}</span>
          <span>{isTr ? "Boyut" : "Size"}</span>
        </div>

        <div className="explorer-list">
          {rows.map((row) => {
            const isSel = selectedId === row.id;
            return (
              <div
                key={row.id}
                data-file-id={row.id}
                className={`explorer-row ${isSel ? "is-selected" : ""} ${
                  row.highlight ? "is-new" : ""
                }`}
              >
                <div className="explorer-cell-name">
                  {renderRowIcon(row.category)}
                  <span>{row.fileName}</span>
                  {row.isNew && (
                    <span className="explorer-new-tag">
                      {isTr ? "YENİ" : "NEW"}
                    </span>
                  )}
                </div>
                <div className="explorer-cell-type">{row.typeLabel}</div>
                <div className="explorer-cell-size">{row.sizeLabel}</div>
              </div>
            );
          })}
        </div>
      </div>

      {activeItem && (
        <div
          className="demo-radial-anchor"
          style={{
            left: `${radialPos.x - 280}px`,
            top: `${radialPos.y - 280}px`,
          }}
        >
          <RadialMenu
            demoPayload={activeItem.payload}
            demoHoverActionId={hoverActionId}
            demoHoverSubId={hoverSubId}
            onDemoDismiss={() => setActiveItem(null)}
          />
        </div>
      )}

      {keyHint.visible && (
        <div
          className="demo-key-hud"
          style={{
            left: `${Math.min(1560, cursor.x + 24)}px`,
            top: `${Math.max(96, cursor.y - 44)}px`,
          }}
        >
          {keyHint.label}
        </div>
      )}

      {progress && (
        <div className="demo-capsule-anchor">
          <ProgressCapsule demoProgress={progress} demoTheme="obsidianGlass" />
        </div>
      )}

      <div className="demo-taskbar">
        <div className="taskbar-center">
          <div className="taskbar-dot win-icon" />
          <div className="taskbar-dot exp-icon active" />
          <div className="taskbar-dot orbit-icon">
            <span />
          </div>
        </div>
        <div className="taskbar-tray">
          <span className="tray-orbit-badge">
            {isTr ? "OrbitConvert • Hazır" : "OrbitConvert • Ready"}
          </span>
          <span className="tray-clock">02:42</span>
        </div>
      </div>

      <div
        className={`demo-cursor ${cursor.clicking ? "is-clicking" : ""}`}
        style={{ left: `${cursor.x}px`, top: `${cursor.y}px` }}
      >
        <div className="demo-cursor-ripple" />
        <svg width="26" height="26" viewBox="0 0 24 24" fill="none">
          <path
            d="M4.5 3.2L19.2 12.1L12.1 13.7L9.1 20.5L4.5 3.2Z"
            fill="#FFFFFF"
            stroke="#0B1020"
            strokeWidth="1.6"
            strokeLinejoin="round"
          />
        </svg>
      </div>
    </div>
  );
}
