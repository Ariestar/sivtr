import { mount, Scroll, View } from "nsh";
import { Window } from "nsh/desktop";

// Fonts are registered before the first frame; theme.json names the same families.
import "../../../assets/fonts/inter-latin-400-normal.woff2";
import "../../../assets/fonts/inter-latin-500-normal.woff2";
import "../../../assets/fonts/inter-latin-600-normal.woff2";
import "../../../assets/fonts/inter-latin-700-normal.woff2";
import "../../../assets/fonts/ibm-plex-mono-latin-400-normal.woff2";
import "../../../assets/fonts/ibm-plex-mono-latin-600-normal.woff2";

// Installs the in-process /api/* dispatcher used by the ported console modules.
import "../../api";
import { StudioCloudPanel } from "../cloud-panel";

const TEST_DRAFT_REVISION = "a".repeat(64);

function PanelTestApp() {
  return (
    <Window id="main">
      <View class="flex-1 min-h-0 min-w-0 bg-paper">
        <Scroll class="min-h-0 flex-1" contentClass="p-4">
          <StudioCloudPanel source="claude/demo" draftRevision={TEST_DRAFT_REVISION} />
        </Scroll>
      </View>
    </Window>
  );
}

mount(() => <PanelTestApp />);
