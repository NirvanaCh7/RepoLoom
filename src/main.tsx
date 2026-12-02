import { createRoot } from "react-dom/client";
import App from "./App";
import { applyTheme, readThemeMode } from "./theme";
import "./styles.css";

// Apply the stored theme before the first render so there is no light/dark flash.
applyTheme(readThemeMode());

// No StrictMode here: its double-invoked effects would trigger two scans on first launch.
createRoot(document.getElementById("root") as HTMLElement).render(<App />);
