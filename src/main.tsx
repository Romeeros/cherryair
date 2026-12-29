import { invoke } from "@tauri-apps/api/core";
import { createRoot } from "react-dom/client";
import { App, type CollapsedMode } from "./App";
import "./styles.css";

document.addEventListener("contextmenu", (event) => {
  const target = event.target;
  if (!(target instanceof Element) || !target.closest("input, textarea")) {
    event.preventDefault();
  }
}, { capture: true });

invoke<CollapsedMode>("get_collapsed_mode").catch(() => "compact" as const).then((initialMode) => {
  createRoot(document.getElementById("root")!).render(<App initialMode={initialMode} />);
});
