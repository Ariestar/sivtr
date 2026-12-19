import { mount } from "nsh";
import { Window } from "nsh/desktop";

// The interface uses the system UI font; only data (commands, IDs, paths and
// tool payloads) uses the bundled IBM Plex Mono faces.
import "./assets/fonts/ibm-plex-mono-latin-400-normal.woff2";
import "./assets/fonts/ibm-plex-mono-latin-600-normal.woff2";

// Installs the in-process /api/* dispatcher used by the ported console modules.
import "./src/api";
import { AppShell } from "./src/app/shell";

function App() {
  return (
    <Window id="main" title="sivtr">
      <AppShell />
    </Window>
  );
}

mount(() => <App />);
