import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Clock,
  FolderOpen,
  History,
  Orbit,
  RefreshCw,
  Save,
  Settings,
  Sparkles,
  Trash2,
  Volume2,
  Wrench,
} from "lucide-react";
import type {
  AppConfig,
  DetectedTools,
  HistoryEntry,
  MissingToolBehavior,
  OutputBehavior,
  ThemeId,
  ToolInfo,
} from "../../types/converter";
import { CATEGORY_ACCENTS, formatBytes } from "../RadialMenu/geometry";
import "./Dashboard.css";

type TabId = "settings" | "tools" | "history";

const DEFAULT_CONFIG: AppConfig = {
  theme: "liquidGlass",
  outputBehavior: "autoDedup",
  deleteSourceAfterSuccess: false,
  missingToolBehavior: "disableWithHint",
  triggerHotkey: "Ctrl+Shift+LeftClick",
  enableExplorerHook: true,
  enableMiddleClickHook: true,
  soundEnabled: true,
  autostart: true,
  maxHistoryEntries: 200,
  customToolPaths: {},
  defaultQuality: 85,
  language: "tr",
};

const THEME_OPTIONS: Array<{
  id: ThemeId;
  name: string;
  desc: string;
  bg: string;
  ring: string;
  accent: string;
  border: string;
}> = [
  {
    id: "liquidGlass",
    name: "Apple Liquid Glass",
    desc: "visionOS / macOS tarzı yüksek saydamlık ve speküler cam",
    bg: "linear-gradient(135deg, rgba(24,28,42,0.88) 0%, rgba(38,48,74,0.82) 100%)",
    ring: "rgba(38, 46, 68, 0.65)",
    accent: "#38BDF8",
    border: "rgba(255, 255, 255, 0.36)",
  },
  {
    id: "liquidGlassLight",
    name: "Apple Frosted Light",
    desc: "macOS açık buzlu cam ve beyaz rim yansıması",
    bg: "linear-gradient(135deg, #e7eef8 0%, #f8fafc 100%)",
    ring: "rgba(255, 255, 255, 0.85)",
    accent: "#0284C7",
    border: "rgba(15, 23, 42, 0.22)",
  },
  {
    id: "obsidianGlass",
    name: "Obsidian Glass",
    desc: "Derin yarı saydam cam ve ayna kenarlar",
    bg: "linear-gradient(135deg, #0d1017 0%, #171e2e 100%)",
    ring: "rgba(18, 24, 38, 0.9)",
    accent: "#38BDF8",
    border: "rgba(255, 255, 255, 0.18)",
  },
  {
    id: "cyberpunkNeon",
    name: "Cyberpunk Neon",
    desc: "Elektrik camgöbeği ve neon parıltı",
    bg: "linear-gradient(135deg, #090617 0%, #1d0c3a 100%)",
    ring: "rgba(18, 10, 42, 0.92)",
    accent: "#00F5D4",
    border: "rgba(0, 245, 212, 0.45)",
  },
  {
    id: "minimalistMonochrome",
    name: "Minimalist Monochrome",
    desc: "Saf grafit kontrast ve sade tipografi",
    bg: "linear-gradient(135deg, #16161a 0%, #242429 100%)",
    ring: "rgba(32, 32, 37, 0.94)",
    accent: "#E4E4E7",
    border: "rgba(255, 255, 255, 0.24)",
  },
  {
    id: "warmAcrylic",
    name: "Warm Acrylic",
    desc: "Sıcak kehribar ve füme akrilik doku",
    bg: "linear-gradient(135deg, #1c1612 0%, #2c2018 100%)",
    ring: "rgba(38, 29, 22, 0.92)",
    accent: "#F59E0B",
    border: "rgba(251, 191, 36, 0.3)",
  },
];

const OUTPUT_BEHAVIORS: Array<{
  id: OutputBehavior;
  title: string;
  desc: string;
}> = [
  {
    id: "autoDedup",
    title: "Otomatik Numaralandır",
    desc: "Aynı dosya varsa dosya (1).ext şeklinde kaydeder",
  },
  {
    id: "overwrite",
    title: "Üzerine Yaz",
    desc: "Mevcut hedef dosyayı doğrudan değiştirir",
  },
  {
    id: "trashExisting",
    title: "Eskiyi Çöp Kutusuna Taşı",
    desc: "Önce eski dosyayı geri dönüşüm kutusuna gönderir",
  },
];

const MISSING_TOOL_BEHAVIORS: Array<{
  id: MissingToolBehavior;
  title: string;
  desc: string;
}> = [
  {
    id: "disableWithHint",
    title: "İpucuyla Devre Dışı Bırak",
    desc: "Dilimi soluk gösterir, üzerine gelince kurulum ipucu verir",
  },
  {
    id: "hide",
    title: "Gizle",
    desc: "Aracı kurulu olmayan işlemleri çarktan gizler",
  },
  {
    id: "promptInstall",
    title: "Kurulum İpucu Göster",
    desc: "Tıklandığında merkezde kurulum rehberini vurgular",
  },
];

async function invokeSaveConfig(nextConfig: AppConfig): Promise<void> {
  try {
    await invoke("save_config", { config: nextConfig });
  } catch {
    await invoke("update_config", { newConfig: nextConfig });
  }
}

async function invokeGetTools(rescan = false): Promise<DetectedTools> {
  if (rescan) {
    try {
      return await invoke<DetectedTools>("rescan_tools");
    } catch {
      // Fallback if rescan_tools is not registered
    }
  }
  try {
    return await invoke<DetectedTools>("get_tools");
  } catch {
    return await invoke<DetectedTools>("get_detected_tools");
  }
}

function basename(filePath: string): string {
  const parts = filePath.split(/[/\\]/);
  return parts[parts.length - 1] || filePath;
}

function formatTimestamp(iso: string): string {
  try {
    return new Intl.DateTimeFormat("tr-TR", {
      day: "2-digit",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

export function Dashboard() {
  const [activeTab, setActiveTab] = useState<TabId>("settings");
  const [config, setConfig] = useState<AppConfig>(DEFAULT_CONFIG);
  const [tools, setTools] = useState<DetectedTools | null>(null);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved" | "error">("idle");
  const [isScanningTools, setIsScanningTools] = useState(false);
  const [isDemoLoading, setIsDemoLoading] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    try {
      const cfg = await invoke<AppConfig>("get_config");
      if (cfg) setConfig(cfg);
    } catch {
      // Keep default outside Tauri
    }

    try {
      const detected = await invokeGetTools(false);
      setTools(detected);
    } catch {
      // Ignore outside Tauri
    }

    try {
      const hist = await invoke<HistoryEntry[]>("get_history");
      setHistory(hist);
    } catch {
      // Ignore outside Tauri
    }
  }, []);

  useEffect(() => {
    void loadAll();
    let disposed = false;
    let unlistenHistory: (() => void) | undefined;
    const attach = async () => {
      const unlisten = await listen("conversion://progress", () => {
        invoke<HistoryEntry[]>("get_history")
          .then((h) => setHistory(h))
          .catch(() => {});
      });
      if (disposed) {
        unlisten();
      } else {
        unlistenHistory = unlisten;
      }
    };
    void attach();
    return () => {
      disposed = true;
      unlistenHistory?.();
    };
  }, [loadAll]);

  const persistConfig = useCallback(async (next: AppConfig) => {
    setConfig(next);
    setSaveState("saving");
    try {
      await invokeSaveConfig(next);
      setSaveState("saved");
      window.setTimeout(() => {
        setSaveState((prev) => (prev === "saved" ? "idle" : prev));
      }, 1800);
    } catch {
      setSaveState("error");
    }
  }, []);

  const handleRescanTools = async () => {
    setIsScanningTools(true);
    try {
      const detected = await invokeGetTools(true);
      setTools(detected);
      setStatusMessage("Araç taraması tamamlandı.");
    } catch {
      setStatusMessage("Araç taraması çalıştırılamadı.");
    } finally {
      setIsScanningTools(false);
      window.setTimeout(() => setStatusMessage(null), 2400);
    }
  };

  const handleClearHistory = async () => {
    try {
      await invoke("clear_history");
      setHistory([]);
    } catch (err) {
      console.error("clear_history failed:", err);
    }
  };

  const handleTestRadial = async () => {
    setIsDemoLoading(true);
    try {
      await invoke("trigger_demo_radial");
    } catch {
      setStatusMessage("Demo radyal menü başlatılamadı.");
      window.setTimeout(() => setStatusMessage(null), 2400);
    } finally {
      setIsDemoLoading(false);
    }
  };

  const handleReveal = async (entry: HistoryEntry) => {
    const path = entry.outputPaths[0] || entry.sourcePaths[0];
    if (!path) return;
    try {
      await invoke("reveal_in_explorer", { path });
    } catch (err) {
      console.error("reveal_in_explorer failed:", err);
    }
  };

  const toolList: ToolInfo[] = useMemo(() => {
    if (!tools) return [];
    return [
      tools.ffmpeg,
      tools.ffprobe,
      tools.pandoc,
      tools.libreoffice,
      tools.calibre,
      tools.ghostscript,
      tools.sevenZip,
      tools.msedge,
      tools.unrar,
      tools.msOffice,
      tools.winrtPdf,
    ];
  }, [tools]);

  const installedCount = toolList.filter((t) => t.installed).length;

  return (
    <div className="dash-root" data-theme={config.theme}>
      <aside className="dash-sidebar">
        <div className="dash-brand">
          <div className="dash-brand-icon">
            <Orbit size={20} strokeWidth={2.1} />
          </div>
          <div>
            <div className="dash-brand-name">OrbitConvert</div>
            <div className="dash-brand-sub">Radyal Dosya Stüdyosu</div>
          </div>
        </div>

        <nav className="dash-nav">
          <button
            type="button"
            className={`dash-nav-item ${activeTab === "settings" ? "is-active" : ""}`}
            onClick={() => setActiveTab("settings")}
          >
            <Settings size={16} />
            <span>Ayarlar</span>
          </button>

          <button
            type="button"
            className={`dash-nav-item ${activeTab === "tools" ? "is-active" : ""}`}
            onClick={() => setActiveTab("tools")}
          >
            <Wrench size={16} />
            <span>Araç Durumu</span>
            {toolList.length > 0 && (
              <span className="dash-nav-pill">
                {installedCount}/{toolList.length}
              </span>
            )}
          </button>

          <button
            type="button"
            className={`dash-nav-item ${activeTab === "history" ? "is-active" : ""}`}
            onClick={() => setActiveTab("history")}
          >
            <History size={16} />
            <span>Dönüşüm Geçmişi</span>
            {history.length > 0 && (
              <span className="dash-nav-pill">{history.length}</span>
            )}
          </button>
        </nav>

        <div className="dash-sidebar-footer">
          <div className="dash-hotkey-box">
            <span className="dash-hotkey-label">Tetikleyici Kısayol</span>
            <kbd className="dash-hotkey-kbd">{config.triggerHotkey}</kbd>
          </div>
          <button
            type="button"
            className="dash-demo-btn"
            disabled={isDemoLoading}
            onClick={handleTestRadial}
          >
            <Sparkles size={15} />
            <span>Radyal Menüyü Test Et</span>
          </button>
        </div>
      </aside>

      <main className="dash-main">
        <header className="dash-header">
          <div>
            <h1 className="dash-title">
              {activeTab === "settings"
                ? "Genel Ayarlar"
                : activeTab === "tools"
                  ? "Harici Araç Durumu"
                  : "Dönüşüm Geçmişi"}
            </h1>
            <p className="dash-subtitle">
              {activeTab === "settings"
                ? "Tema, çıktı davranışı, kalite ve sistem tetikleyicilerini yapılandırın."
                : activeTab === "tools"
                  ? "FFmpeg, LibreOffice, Calibre, Pandoc ve yerleşik motorların durumu."
                  : "Son yapılan dosya dönüşümleri, boyut kazanımları ve çıktı klasörleri."}
            </p>
          </div>

          <div className="dash-header-actions">
            {statusMessage && (
              <span className="dash-toast">{statusMessage}</span>
            )}

            {activeTab === "settings" && (
              <button
                type="button"
                className="dash-primary-btn"
                onClick={() => void persistConfig(config)}
              >
                <Save size={14} />
                <span>
                  {saveState === "saving"
                    ? "Kaydediliyor..."
                    : saveState === "saved"
                      ? "Kaydedildi"
                      : "Kaydet"}
                </span>
              </button>
            )}

            {activeTab === "tools" && (
              <button
                type="button"
                className="dash-primary-btn"
                disabled={isScanningTools}
                onClick={() => void handleRescanTools()}
              >
                <RefreshCw
                  size={14}
                  className={isScanningTools ? "spin" : ""}
                />
                <span>{isScanningTools ? "Taranıyor..." : "Yeniden Tara"}</span>
              </button>
            )}

            {activeTab === "history" && (
              <button
                type="button"
                className="dash-danger-btn"
                disabled={history.length === 0}
                onClick={() => void handleClearHistory()}
              >
                <Trash2 size={14} />
                <span>Geçmişi Temizle</span>
              </button>
            )}
          </div>
        </header>

        <div className="dash-content">
          {activeTab === "settings" && (
            <div className="settings-stack">
              {/* Theme Selector */}
              <section className="dash-card">
                <div className="dash-card-head">
                  <h2>Görünüm Teması</h2>
                  <span className="dash-card-badge">Canlı Önizleme</span>
                </div>
                <div className="theme-grid">
                  {THEME_OPTIONS.map((t) => {
                    const selected = config.theme === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        className={`theme-card ${selected ? "is-selected" : ""}`}
                        onClick={() =>
                          void persistConfig({ ...config, theme: t.id })
                        }
                      >
                        <div
                          className="theme-preview"
                          style={{
                            background: t.bg,
                            borderColor: t.border,
                          }}
                        >
                          <div
                            className="theme-mini-wheel"
                            style={{
                              background: t.ring,
                              borderColor: t.accent,
                              boxShadow: `0 0 14px ${t.accent}40`,
                            }}
                          >
                            <span
                              className="theme-mini-dot"
                              style={{ background: t.accent }}
                            />
                          </div>
                        </div>
                        <div className="theme-info">
                          <div className="theme-name">{t.name}</div>
                          <div className="theme-desc">{t.desc}</div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </section>

              {/* Output & Missing Tool Behaviors */}
              <div className="dash-two-col">
                <section className="dash-card">
                  <div className="dash-card-head">
                    <h2>Çıktı Dosya Davranışı</h2>
                  </div>
                  <div className="radio-list">
                    {OUTPUT_BEHAVIORS.map((item) => (
                      <label
                        key={item.id}
                        className={`radio-row ${config.outputBehavior === item.id ? "is-selected" : ""}`}
                      >
                        <input
                          type="radio"
                          name="outputBehavior"
                          checked={config.outputBehavior === item.id}
                          onChange={() =>
                            void persistConfig({
                              ...config,
                              outputBehavior: item.id,
                            })
                          }
                        />
                        <div>
                          <div className="radio-title">{item.title}</div>
                          <div className="radio-desc">{item.desc}</div>
                        </div>
                      </label>
                    ))}
                  </div>
                </section>

                <section className="dash-card">
                  <div className="dash-card-head">
                    <h2>Eksik Araç Davranışı</h2>
                  </div>
                  <div className="radio-list">
                    {MISSING_TOOL_BEHAVIORS.map((item) => (
                      <label
                        key={item.id}
                        className={`radio-row ${config.missingToolBehavior === item.id ? "is-selected" : ""}`}
                      >
                        <input
                          type="radio"
                          name="missingToolBehavior"
                          checked={config.missingToolBehavior === item.id}
                          onChange={() =>
                            void persistConfig({
                              ...config,
                              missingToolBehavior: item.id,
                            })
                          }
                        />
                        <div>
                          <div className="radio-title">{item.title}</div>
                          <div className="radio-desc">{item.desc}</div>
                        </div>
                      </label>
                    ))}
                  </div>
                </section>
              </div>

              {/* Quality & Toggles */}
              <section className="dash-card">
                <div className="dash-card-head">
                  <h2>Kalite & Sistem Tercihleri</h2>
                </div>

                <div className="quality-row">
                  <div className="quality-label-group">
                    <span className="toggle-title">Varsayılan Kalite</span>
                    <span className="toggle-desc">
                      Görsel ve medya sıkıştırmada kullanılan hedef kalite seviyesi
                    </span>
                  </div>
                  <div className="quality-control">
                    <input
                      type="range"
                      min={10}
                      max={100}
                      step={5}
                      value={config.defaultQuality}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          defaultQuality: Number(e.target.value),
                        }))
                      }
                      onMouseUp={(e) =>
                        void persistConfig({
                          ...config,
                          defaultQuality: Number(e.currentTarget.value),
                        })
                      }
                      onKeyUp={(e) =>
                        void persistConfig({
                          ...config,
                          defaultQuality: Number(e.currentTarget.value),
                        })
                      }
                    />
                    <span className="quality-value">%{config.defaultQuality}</span>
                  </div>
                </div>

                <div className="toggle-list">
                  <label className="toggle-row">
                    <div>
                      <div className="toggle-title">
                        <Volume2 size={14} className="inline-icon" />
                        Ses Efektleri
                      </div>
                      <div className="toggle-desc">
                        Radyal menü açılış, gezinme ve seçim ses geri bildirimleri
                      </div>
                    </div>
                    <input
                      type="checkbox"
                      className="oc-switch"
                      checked={config.soundEnabled}
                      onChange={(e) =>
                        void persistConfig({
                          ...config,
                          soundEnabled: e.target.checked,
                        })
                      }
                    />
                  </label>

                  <label className="toggle-row">
                    <div>
                      <div className="toggle-title">
                        Windows Gezgini Kancası
                      </div>
                      <div className="toggle-desc">
                        Dosya veya klasör üzerinde Ctrl+Shift+Sol Tık ile radyal çarkı açar
                      </div>
                    </div>
                    <input
                      type="checkbox"
                      className="oc-switch"
                      checked={config.enableExplorerHook}
                      onChange={(e) =>
                        void persistConfig({
                          ...config,
                          enableExplorerHook: e.target.checked,
                        })
                      }
                    />
                  </label>

                  <label className="toggle-row">
                    <div>
                      <div className="toggle-title">
                        Otomatik Başlatma (Autostart)
                      </div>
                      <div className="toggle-desc">
                        Oturum açıldığında OrbitConvert sistem tepsisinde hazır başlar
                      </div>
                    </div>
                    <input
                      type="checkbox"
                      className="oc-switch"
                      checked={config.autostart}
                      onChange={(e) =>
                        void persistConfig({
                          ...config,
                          autostart: e.target.checked,
                        })
                      }
                    />
                  </label>
                </div>
              </section>
            </div>
          )}

          {activeTab === "tools" && (
            <div className="tools-grid">
              {toolList.length === 0 ? (
                <div className="dash-empty">
                  <Activity size={28} />
                  <p>Araç bilgileri yükleniyor veya arka uç bağlantısı yok.</p>
                </div>
              ) : (
                toolList.map((tool) => (
                  <div
                    key={tool.name}
                    className={`tool-card ${tool.installed ? "is-ok" : "is-missing"}`}
                  >
                    <div className="tool-card-top">
                      <div className="tool-name">{tool.name}</div>
                      <span
                        className={`tool-badge ${tool.installed ? "is-ok" : "is-missing"}`}
                      >
                        {tool.installed ? (
                          <>
                            <CheckCircle2 size={12} /> Kurulu
                          </>
                        ) : (
                          <>
                            <AlertTriangle size={12} /> Eksik
                          </>
                        )}
                      </span>
                    </div>

                    {tool.version && (
                      <div className="tool-meta">Sürüm: {tool.version}</div>
                    )}
                    {tool.path && (
                      <div className="tool-path" title={tool.path}>
                        {tool.path}
                      </div>
                    )}
                    {!tool.installed && tool.installHint && (
                      <div className="tool-hint">{tool.installHint}</div>
                    )}
                  </div>
                ))
              )}
            </div>
          )}

          {activeTab === "history" && (
            <div className="history-list">
              {history.length === 0 ? (
                <div className="dash-empty">
                  <Clock size={28} />
                  <p>Henüz kayıtlı bir dönüşüm geçmişi yok.</p>
                </div>
              ) : (
                history.map((entry) => {
                  const accent = CATEGORY_ACCENTS[entry.category] ?? "#38BDF8";
                  const primarySource = entry.sourcePaths[0]
                    ? basename(entry.sourcePaths[0])
                    : "Dosya";
                  const countExtra =
                    entry.sourcePaths.length > 1
                      ? ` (+${entry.sourcePaths.length - 1})`
                      : "";
                  const hasTarget =
                    entry.outputPaths.length > 0 || entry.sourcePaths.length > 0;

                  return (
                    <div key={entry.id} className="history-row">
                      <span
                        className="history-dot"
                        style={{ background: accent }}
                      />
                      <div className="history-main">
                        <div className="history-top">
                          <span className="history-files">
                            {primarySource}
                            {countExtra}
                          </span>
                          <span className="history-action-pill">
                            {entry.actionId}
                          </span>
                          <span
                            className={`history-status ${entry.success ? "is-ok" : "is-fail"}`}
                          >
                            {entry.success ? "Başarılı" : "Hata"}
                          </span>
                        </div>
                        <div className="history-meta">
                          <span>{formatTimestamp(entry.timestamp)}</span>
                          <span>•</span>
                          <span>
                            {formatBytes(entry.inputSizeBytes)}
                            {entry.outputSizeBytes > 0
                              ? ` → ${formatBytes(entry.outputSizeBytes)}`
                              : ""}
                          </span>
                          <span>•</span>
                          <span>{(entry.durationMs / 1000).toFixed(2)}s</span>
                        </div>
                        {!entry.success && entry.errorMessage && (
                          <div className="history-error">
                            {entry.errorMessage}
                          </div>
                        )}
                      </div>

                      {hasTarget && (
                        <button
                          type="button"
                          className="history-reveal-btn"
                          onClick={() => void handleReveal(entry)}
                        >
                          <FolderOpen size={13} />
                          <span>Klasörde Aç</span>
                        </button>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      </main>
    </div>
  );
}

export default Dashboard;
