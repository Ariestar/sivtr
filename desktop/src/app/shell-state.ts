import { signal } from "nsh";
import { setColorScheme } from "nsh";

export type AppearanceMode = "system" | "light" | "dark";

/** Shared shell preferences: sidebar visibility, command palette and appearance. */
export const sidebarOpen = signal(true);
export const sidebarWidth = signal(224);
export const paletteOpen = signal(false);
export const appearance = signal<AppearanceMode>("system");

export function toggleSidebar(): void {
  sidebarOpen.update((open) => !open);
}

export function openPalette(): void {
  paletteOpen.set(true);
}

export function closePalette(): void {
  paletteOpen.set(false);
}

export function setAppearance(mode: AppearanceMode): void {
  appearance.set(mode);
  setColorScheme(mode);
}
