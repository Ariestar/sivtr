/**
 * Design tokens for the web app and the hosted share page.
 *
 * `design-tokens.json` is the single source of truth. The web theme is emitted
 * into `app/tokens.generated.css` at build time; the Worker builds the same
 * declarations for its system-preference theme.
 */
import tokens from "./design-tokens.json";

export type TokenSet = Record<string, string>;

export const lightTokens = tokens.light;
export const darkTokens = tokens.dark;

export function tokenDeclarations(values: TokenSet): string {
  return Object.entries(values)
    .map(([name, value]) => `--${name}:${value};`)
    .join("");
}

/** Light tokens under `:root`, dark tokens under the explicit `.dark` class. */
export function webTokenCss(): string {
  return `:root{color-scheme:light;${tokenDeclarations(lightTokens)}}\n.dark{color-scheme:dark;${tokenDeclarations(darkTokens)}}\n`;
}

/** Light tokens under `:root`, dark tokens under system preference. */
export function shareTokenCss(): string {
  return `:root{color-scheme:light;${tokenDeclarations(lightTokens)}}@media (prefers-color-scheme:dark){:root{color-scheme:dark;${tokenDeclarations(darkTokens)}}}`;
}
