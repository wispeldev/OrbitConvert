/**
 * Shared TypeScript contracts mirroring `src-tauri/src/types.rs`.
 * All Rust structs/enums serialize with `#[serde(rename_all = "camelCase")]`.
 */

export type FileCategory =
  | "image"
  | "video"
  | "audio"
  | "document"
  | "archive"
  | "data"
  | "ebook"
  | "office"
  | "folder"
  | "mixed"
  | "unknown";

export type ThemeId =
  | "liquidGlass"
  | "liquidGlassLight"
  | "obsidianGlass"
  | "cyberpunkNeon"
  | "minimalistMonochrome"
  | "warmAcrylic";

export type OutputBehavior = "autoDedup" | "overwrite" | "trashExisting";

export type MissingToolBehavior = "hide" | "disableWithHint" | "promptInstall";

export interface SubAction {
  id: string;
  label: string;
  targetExt?: string | null;
  options?: Record<string, unknown> | null;
  requiresTool?: string | null;
  available: boolean;
  hint?: string | null;
}

export interface RadialAction {
  id: string;
  label: string;
  icon: string;
  targetExt?: string | null;
  category: FileCategory;
  converterId: string;
  isPrimary: boolean;
  requiresTool?: string | null;
  available: boolean;
  hint?: string | null;
  subActions: SubAction[];
}

export interface RadialMenuPayload {
  files: string[];
  displayName: string;
  totalSizeBytes: number;
  category: FileCategory;
  cursorX: number;
  cursorY: number;
  windowX: number;
  windowY: number;
  actions: RadialAction[];
  theme: ThemeId;
  missingToolBehavior: MissingToolBehavior;
  soundEnabled: boolean;
  language?: string;
}

export interface ConvertOptions {
  actionId: string;
  targetExt?: string | null;
  quality?: number | null;
  width?: number | null;
  height?: number | null;
  scale?: number | null;
  preset?: string | null;
  outputDir?: string | null;
  outputBehavior?: OutputBehavior | null;
  deleteSource?: boolean | null;
  extra?: Record<string, unknown> | null;
}

export type ConvertError =
  | { kind: "unsupportedFormat"; message: string }
  | { kind: "missingTool"; message: string }
  | { kind: "invalidInput"; message: string }
  | { kind: "io"; message: string }
  | { kind: "conversionFailed"; message: string }
  | { kind: "cancelled"; message: string }
  | { kind: "internal"; message: string };

export type ProgressStatus =
  | "queued"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export interface ProgressUpdate {
  jobId: string;
  fileIndex: number;
  totalFiles: number;
  sourcePath: string;
  outputPath?: string | null;
  actionLabel: string;
  inputSizeBytes: number;
  outputSizeBytes: number;
  percent: number;
  status: ProgressStatus;
  message?: string | null;
  elapsedMs: number;
}

export interface ToolInfo {
  name: string;
  installed: boolean;
  path?: string | null;
  version?: string | null;
  installHint?: string | null;
}

export interface DetectedTools {
  ffmpeg: ToolInfo;
  ffprobe: ToolInfo;
  pandoc: ToolInfo;
  libreoffice: ToolInfo;
  calibre: ToolInfo;
  ghostscript: ToolInfo;
  sevenZip: ToolInfo;
  msedge: ToolInfo;
  unrar: ToolInfo;
  msOffice: ToolInfo;
  winrtPdf: ToolInfo;
}

export interface HistoryEntry {
  id: string;
  timestamp: string;
  sourcePaths: string[];
  outputPaths: string[];
  actionId: string;
  converterId: string;
  category: FileCategory;
  inputSizeBytes: number;
  outputSizeBytes: number;
  success: boolean;
  durationMs: number;
  errorMessage?: string | null;
}

export interface AppConfig {
  theme: ThemeId;
  outputBehavior: OutputBehavior;
  deleteSourceAfterSuccess: boolean;
  missingToolBehavior: MissingToolBehavior;
  triggerHotkey: string;
  enableExplorerHook: boolean;
  enableMiddleClickHook: boolean;
  soundEnabled: boolean;
  autostart: boolean;
  maxHistoryEntries: number;
  customToolPaths: Record<string, string>;
  defaultQuality: number;
  language: string;
}
