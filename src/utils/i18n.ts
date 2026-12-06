import type { ProgressStatus } from "../types/converter";

export type ResolvedLang = "en" | "tr";

export function resolveLanguage(pref?: string | null): ResolvedLang {
  const norm = (pref ?? "auto").trim().toLowerCase();
  if (norm === "tr") return "tr";
  if (norm === "en") return "en";
  if (typeof navigator !== "undefined" && navigator.language) {
    return navigator.language.toLowerCase().startsWith("tr") ? "tr" : "en";
  }
  return "en";
}

const ACTION_LABEL_EN: Record<string, string> = {
  "PDF'e Çevir": "To PDF",
  "Sıkıştır": "Compress",
  "Boyut / Kalite": "Size / Quality",
  "Diğer Formatlar": "More Formats",
  "Codec Değiştir": "Change Codec",
  "Sesi Ayır": "Extract Audio",
  "Görsele Çevir": "To Image",
  "PDF Sıkıştır": "Compress PDF",
  "Sayfalara Böl": "Split Pages",
  "Metne Çevir (TXT)": "To Text (TXT)",
  "Metne Çevir": "To Text",
  "EPUB'a Çevir": "To EPUB",
  "Tek PDF'te Birleştir": "Merge into PDF",
  "ZIP Yap": "Pack ZIP",
  "7Z Yap": "Pack 7Z",
  "TAR.GZ Yap": "Pack TAR.GZ",
  "Buraya Çıkar": "Extract Here",
  "ZIP'e Dönüştür": "To ZIP",
  "7Z'ye Dönüştür": "To 7Z",
  "JSON'a Çevir": "To JSON",
  "YAML'a Çevir": "To YAML",
  "TOML'a Çevir": "To TOML",
  "CSV'ye Çevir": "To CSV",
  "HTML'e Çevir": "To HTML",
  "Markdown'a Çevir": "To Markdown",
  "Standart (CRF 28)": "Standard (CRF 28)",
  "Küçük Boyut (<10MB)": "Small Size (<10MB)",
  "%85 Kalite": "85% Quality",
  "%70 Kalite": "70% Quality",
  "%50 Küçült": "50% Size",
  "%75 Ölçek": "75% Scale",
  "%50 Ölçek": "50% Scale",
  "1080p Sığdır": "Fit 1080p",
  "720p Sığdır": "Fit 720p",
};

export function localizeActionLabel(
  label: string,
  lang: ResolvedLang
): string {
  if (lang === "tr") return label;
  return ACTION_LABEL_EN[label] ?? label;
}

export function localizeHint(
  hint: string | null | undefined,
  requiresTool: string | null | undefined,
  lang: ResolvedLang
): string | null {
  if (lang === "tr") {
    return hint ?? (requiresTool ? `${requiresTool} kurulu değil` : null);
  }
  if (!hint && !requiresTool) return null;
  if (hint) {
    if (hint.includes("LibreOffice") && hint.includes("kurulu")) {
      return "LibreOffice or MS Office is not installed";
    }
    if (hint.includes("RAR") && hint.includes("7-Zip")) {
      return "7-Zip or UnRAR is required to extract RAR archives";
    }
    if (hint.toLowerCase().includes("ffmpeg")) {
      return "FFmpeg is not installed or not on PATH";
    }
  }
  return requiresTool ? `${requiresTool} is not installed` : hint ?? null;
}

export function formatStatusBadge(
  status: ProgressStatus,
  lang: ResolvedLang
): string {
  if (lang === "tr") {
    switch (status) {
      case "queued":
        return "Sırada";
      case "running":
        return "İşleniyor";
      case "completed":
        return "Tamamlandı";
      case "failed":
        return "Hata";
      case "cancelled":
        return "İptal";
    }
  }
  switch (status) {
    case "queued":
      return "Queued";
    case "running":
      return "Running";
    case "completed":
      return "Completed";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Cancelled";
  }
}

export const TEXTS = {
  en: {
    brandSub: "Radial File Converter",
    tabSettings: "Settings",
    tabTools: "Tool Health",
    tabHistory: "History",
    testRadial: "Test Radial Menu",
    readyTools: (n: number, total: number) => `${n} / ${total} tools ready`,
    saveBtn: "Save",
    savingBtn: "Saving...",
    savedMsg: "Saved",
    settingsTitle: "Preferences & Appearance",
    settingsSub: "Configure radial wheel theme, trigger shortcut, language, and output behavior.",
    languageTitle: "Language",
    languageSub: "Automatically follows Windows language or switch manually",
    langAuto: "Auto (System Language)",
    langEn: "English",
    langTr: "Türkçe",
    shortcutTitle: "Trigger Shortcut",
    shortcutSub: "Shortcut to summon the radial menu in File Explorer or Desktop",
    themeTitle: "Theme",
    themeSub: "Liquid Glass uses native transparent blur across all surfaces",
    outputTitle: "Output File Behavior",
    outputSub: "What to do when the target filename already exists",
    missingToolTitle: "Missing External Tool Behavior",
    missingToolSub: "How slices requiring uninstalled tools appear in the wheel",
    qualityTitle: "Default Quality",
    qualitySub: "Applies to image and compression conversions",
    generalTitle: "General Behavior",
    soundLabel: "Tactile sound effects",
    soundDesc: "Subtle Web Audio feedback on hover and click",
    hookLabel: "Explorer & Desktop global hook",
    hookDesc: "Activate trigger shortcut globally over Windows Explorer & Desktop",
    autostartLabel: "Launch at Windows startup",
    autostartDesc: "Start silently in system tray when Windows boots",
    deleteSrcLabel: "Move source to Recycle Bin on success",
    deleteSrcDesc: "Safely trashes original file only after conversion succeeds",
    toolsTitle: "External & System Tools",
    toolsSub: "Built-in Pure Rust & WinRT engines work without external installs; optional tools expand format support.",
    rescanBtn: "Rescan",
    rescanningBtn: "Scanning...",
    installed: "Installed",
    missing: "Not Installed",
    historyTitle: "Conversion History",
    historySub: (n: number) => `${n} recorded conversions`,
    clearHistory: "Clear History",
    noHistory: "No conversions yet. Trigger the radial menu on any file to start!",
    revealFolder: "Show in Folder",
    moreLabel: "More ▸",
    moreHint: "More conversion options",
    optionsCount: (n: number) => `${n} options`,
    filesCount: (n: number) => `${n} files`,
    installNotInstalled: (name: string) => `${name} is not installed on your PC`,
    installDefaultMsg: (name: string) =>
      `${name} is required for this conversion. Install it from the official link below and click Rescan in Settings.`,
    openDownloadPage: "Open Download Page ↗",
    closeLabel: "Close",
  },
  tr: {
    brandSub: "Radyal Dosya Dönüştürücü",
    tabSettings: "Ayarlar",
    tabTools: "Araç Durumu",
    tabHistory: "Geçmiş",
    testRadial: "Radyal Menüyü Test Et",
    readyTools: (n: number, total: number) => `${n} / ${total} araç hazır`,
    saveBtn: "Kaydet",
    savingBtn: "Kaydediliyor...",
    savedMsg: "Kaydedildi",
    settingsTitle: "Tercihler & Görünüm",
    settingsSub: "Radyal menü temasını, tetikleme kısayolunu, dili ve çıktı davranışını yönetin.",
    languageTitle: "Uygulama Dili",
    languageSub: "Sistem diline göre otomatik geçer veya manuel seçilebilir",
    langAuto: "Otomatik (Sistem Dili)",
    langEn: "English",
    langTr: "Türkçe",
    shortcutTitle: "Tetikleme Kısayolu",
    shortcutSub: "Dosya Gezgini veya Masaüstünde radyal menüyü açan kısayol",
    themeTitle: "Tema",
    themeSub: "Liquid Glass tüm pencerelerde gerçek şeffaf cam bulanıklığı kullanır",
    outputTitle: "Çıktı Dosya Davranışı",
    outputSub: "Hedef dosya adı zaten varsa nasıl davranılsın",
    missingToolTitle: "Eksik Araç Seçenekleri",
    missingToolSub: "Kurulu olmayan araç gerektiren dilimler nasıl görünsün",
    qualityTitle: "Varsayılan Kalite",
    qualitySub: "Görsel ve sıkıştırma dönüşümlerinde kullanılır",
    generalTitle: "Genel Davranış",
    soundLabel: "Dokunsal ses efektleri",
    soundDesc: "Üzerine gelince ve tıklayınca hafif ses geri bildirimi",
    hookLabel: "Explorer & Masaüstü global yakalama",
    hookDesc: "Windows Dosya Gezgini ve Masaüstünde kısayolu etkinleştirir",
    autostartLabel: "Windows başlangıcında çalıştır",
    autostartDesc: "Sistem açılışında sistem tepsisinde sessizce başlar",
    deleteSrcLabel: "Dönüşünce orijinali Çöp Kutusuna taşı",
    deleteSrcDesc: "Yalnızca başarılı dönüşümden sonra kaynak dosyayı siler",
    toolsTitle: "Harici & Sistem Araçları",
    toolsSub: "Saf Rust ve WinRT motorları kurulumsuz çalışır; opsiyonel araçlar ek formatları açar.",
    rescanBtn: "Yeniden Tara",
    rescanningBtn: "Taranıyor...",
    installed: "Kurulu",
    missing: "Kurulu Değil",
    historyTitle: "Dönüşüm Geçmişi",
    historySub: (n: number) => `${n} kayıtlı dönüşüm`,
    clearHistory: "Geçmişi Temizle",
    noHistory: "Henüz dönüşüm kaydı yok. Başlamak için herhangi bir dosyada radyal menüyü açın!",
    revealFolder: "Klasörde Göster",
    moreLabel: "Diğer ▸",
    moreHint: "Diğer dönüşüm seçenekleri",
    optionsCount: (n: number) => `${n} seçenek`,
    filesCount: (n: number) => `${n} dosya`,
    installNotInstalled: (name: string) => `${name} bilgisayarınızda yüklü değil`,
    installDefaultMsg: (name: string) =>
      `${name} kurulu olmadığı için bu dönüşüm pasif. Aşağıdaki bağlantıdan yükleyip Ayarlar > Araç Durumu'ndan "Yeniden Tara" yapabilirsiniz.`,
    openDownloadPage: "İndirme Sayfasını Aç ↗",
    closeLabel: "Kapat",
  },
} as const;
