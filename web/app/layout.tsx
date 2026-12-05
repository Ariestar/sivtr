import type { Metadata, Viewport } from "next";
import { cookies } from "next/headers";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/inter/700.css";
import "@fontsource/ibm-plex-mono/400.css";
import "@fontsource/ibm-plex-mono/600.css";
import "./tokens.generated.css";
import "./globals.css";
import { Providers } from "./providers";
import { AppShell } from "@/components/app-shell";

export const metadata: Metadata = {
  title: "sivtr — session history cloud",
  description: "Browse, synchronize, and share terminal and AI session history.",
};

export const viewport: Viewport = {
  themeColor: "#000000",
};

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  const collapsed = (await cookies()).get("sivtr_sidebar_collapsed")?.value === "true";
  return (
    <html lang="en" suppressHydrationWarning>
      <body>
        <Providers>
          <AppShell initialCollapsed={collapsed}>{children}</AppShell>
        </Providers>
      </body>
    </html>
  );
}
