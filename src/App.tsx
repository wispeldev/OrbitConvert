import { useEffect, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { RadialMenu } from "./components/RadialMenu/RadialMenu";
import { ProgressCapsule } from "./components/ProgressCapsule/ProgressCapsule";
import { Dashboard } from "./components/Dashboard/Dashboard";
import { ShowcaseStage } from "./components/Showcase/ShowcaseStage";

type WindowLabel =
  | "radial-overlay"
  | "progress-capsule"
  | "settings-dashboard"
  | string;

export function App() {
  const showcaseMode =
    typeof window !== "undefined"
      ? new URLSearchParams(window.location.search).get("showcase")
      : null;

  if (showcaseMode === "card" || showcaseMode === "demo") {
    return <ShowcaseStage mode={showcaseMode} />;
  }

  return <TauriRouter />;
}

function TauriRouter() {
  const [label, setLabel] = useState<WindowLabel>(() => {
    try {
      return getCurrentWebviewWindow().label;
    } catch {
      return "settings-dashboard";
    }
  });

  useEffect(() => {
    try {
      const win = getCurrentWebviewWindow();
      setLabel(win.label);
    } catch {
      setLabel("settings-dashboard");
    }
  }, []);

  switch (label) {
    case "radial-overlay":
      return <RadialMenu />;
    case "progress-capsule":
      return <ProgressCapsule />;
    case "settings-dashboard":
    default:
      return <Dashboard />;
  }
}

export default App;
