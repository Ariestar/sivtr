import { mount } from "nsh";
import { Window } from "nsh/desktop";

// Fonts are registered before the first frame; theme.json names the same families.
import "./assets/fonts/inter-latin-400-normal.woff2";
import "./assets/fonts/inter-latin-500-normal.woff2";
import "./assets/fonts/inter-latin-600-normal.woff2";
import "./assets/fonts/inter-latin-700-normal.woff2";
import "./assets/fonts/ibm-plex-mono-latin-400-normal.woff2";
import "./assets/fonts/ibm-plex-mono-latin-600-normal.woff2";

// Installs the in-process /api/* dispatcher used by the ported console modules.
import "./src/api";
import { AppShell } from "./src/app/shell";

function App() {
  return (
    <Window id="main">
      <AppShell />
    </Window>
  );
}

mount(() => <App />);
