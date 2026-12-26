/**
 * Design tokens for the hosted public share page.
 *
 * `design-tokens.json` is the source of truth for these tokens; the Worker
 * builds the declarations for its system-preference theme.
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
