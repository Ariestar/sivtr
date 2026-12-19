"use client";

import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  Clapperboard,
  Cloud,
  Database,
  GitBranch,
  HardDrive,
  KeyRound,
  LayoutDashboard,
  LibraryBig,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Settings,
  Share2,
} from "lucide-react";
import { ThemeToggle } from "@/components/theme-toggle";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn, fetchJson } from "@/lib/utils";
import type { CloudStatus } from "@/lib/types";

const nav = [
  { href: "/", label: "Overview", icon: LayoutDashboard },
  { href: "/library", label: "Library", icon: LibraryBig },
  { href: "/studio", label: "Studio", icon: Clapperboard },
  { href: "/shares", label: "Shares", icon: Share2 },
  { href: "/cloud", label: "Cloud", icon: Cloud },
  { href: "/settings", label: "Settings", icon: Settings },
];

function titleFor(pathname: string) {
  const found = nav.find((item) => item.href === pathname);
  if (found) return found.label;
  if (pathname.startsWith("/sessions/")) return "Session";
  if (pathname.startsWith("/studio")) return "Studio";
  return "Catalog";
}

function isActive(pathname: string, href: string) {
  if (href === "/") return pathname === "/";
  if (href === "/library") return pathname.startsWith("/library") || pathname.startsWith("/sessions");
  if (href === "/studio") return pathname.startsWith("/studio");
  return pathname.startsWith(href);
}

export function AppShell({
  children,
  initialCollapsed = false,
}: {
  children: React.ReactNode;
  initialCollapsed?: boolean;
}) {
  const pathname = usePathname();
  const router = useRouter();
  const queryClient = useQueryClient();
  const [collapsed, setCollapsed] = useState(initialCollapsed);
  useEffect(() => {
    document.cookie = `sivtr_sidebar_collapsed=${collapsed}; path=/; max-age=31536000; samesite=lax`;
  }, [collapsed]);
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });
  const sync = useMutation({
    mutationFn: () => fetchJson<{ generation?: number }>("/api/sync", { method: "POST" }),
    onSuccess: (data) => {
      toast.success(`Generation ${data.generation ?? "ready"}`);
      queryClient.invalidateQueries();
      router.refresh();
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Sync failed"),
  });
  const status = cloud.data?.cloudStatus;
  const remote = status?.remote;
  const generation = status?.generation ?? "—";
  const localOnly = status?.missing.length ?? 0;
  const cloudOnly = status ? Math.max(0, status.remoteSessions - Math.max(0, status.localSessions - localOnly)) : 0;
  const pending = status ? status.changed.length + localOnly + cloudOnly : 0;
  const cloudLabel = cloud.isLoading
    ? "checking cloud"
    : cloud.isError
      ? "cloud unavailable"
      : !status
        ? "local only"
        : pending > 0
          ? `${pending} pending`
          : "in sync";
  const cloudChipTone = !status
    ? "border-rule bg-surface text-muted"
    : pending > 0
      ? "border-warn/30 bg-warn/5 text-warn"
      : "border-verified/30 bg-verified/5 text-verified";

  return (
    <div className={cn("h-screen overflow-hidden md:grid", collapsed ? "md:grid-cols-[56px_1fr]" : "md:grid-cols-[208px_1fr]")}>
      <a href="#main-content" className="sr-only z-50 rounded-sm bg-accent px-3 py-2 text-xs font-medium text-accent-ink focus:not-sr-only focus:fixed focus:left-3 focus:top-3">Skip to main content</a>
      <aside className="hidden h-full flex-col border-r border-rule bg-rail text-white md:flex" aria-label="Primary navigation">
        <div className={cn("flex h-12 items-center border-b border-white/10", collapsed ? "justify-center px-0" : "justify-between px-4")}>
          <Link href="/" className="flex items-center gap-2 text-sm font-semibold">
            <span className="grid h-5 w-5 place-items-center rounded-sm border border-white/30 font-mono text-[10px]">S</span>
            {!collapsed && "sivtr"}
          </Link>
          {!collapsed && (
            <button type="button" onClick={() => setCollapsed(true)} aria-label="Collapse sidebar" title="Collapse sidebar" className="rounded-sm p-1 text-white/45 hover:bg-white/5 hover:text-white">
              <PanelLeftClose className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
        <nav className="flex-1 space-y-0.5 p-2">
          {collapsed && (
            <button type="button" onClick={() => setCollapsed(false)} aria-label="Expand sidebar" title="Expand sidebar" className="mb-2 flex h-8 w-full items-center justify-center rounded-md text-white/45 hover:bg-white/5 hover:text-white">
              <PanelLeftOpen className="h-3.5 w-3.5" />
            </button>
          )}
          {nav.map((item) => {
            const active = isActive(pathname, item.href);
            const Icon = item.icon;
            return (
              <Tooltip key={item.href}>
                <TooltipTrigger asChild>
                  <Link
                    href={item.href}
                    aria-label={item.label}
                    title={item.label}
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "flex h-8 items-center rounded-md text-xs text-white/65 transition-colors hover:bg-white/5 hover:text-white",
                      collapsed ? "justify-center px-0" : "gap-2.5 px-2.5",
                      active && "bg-white/10 text-white",
                    )}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" />
                    {!collapsed && item.label}
                  </Link>
                </TooltipTrigger>
                <TooltipContent side="right">{item.label}</TooltipContent>
              </Tooltip>
            );
          })}
        </nav>
        <div className={cn("flex border-t border-white/10 py-3", collapsed ? "flex-col items-center gap-1 px-0" : "items-center justify-around px-2")}>
          {[
            { icon: KeyRound, label: "Managed key", href: "/settings" },
            { icon: Database, label: "Server decrypt", href: "/settings" },
            { icon: GitBranch, label: `Generation ${generation}`, href: "/cloud" },
          ].map(({ icon: Icon, label, href }) => (
            <Tooltip key={label}>
              <TooltipTrigger asChild>
                <Link href={href} aria-label={label} className="rounded-sm p-1.5 text-white/45 hover:bg-white/5 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent">
                  <Icon className="h-3.5 w-3.5" />
                </Link>
              </TooltipTrigger>
              <TooltipContent side="right">{label}</TooltipContent>
            </Tooltip>
          ))}
        </div>
      </aside>

      <div className="flex h-screen min-h-0 min-w-0 flex-col">
        <header className="z-30 shrink-0 border-b border-rule bg-card">
          <div className="flex h-12 items-center gap-2 px-3 md:px-4">
            <h1 className="shrink-0 text-sm font-semibold text-ink">{titleFor(pathname)}</h1>
            <Tooltip>
              <TooltipTrigger asChild>
                <Link
                  href="/cloud"
                  aria-label={`Cloud status: ${cloudLabel}. Open cloud`}
                  className={cn(
                    "inline-flex h-6 min-w-0 max-w-[160px] items-center gap-1.5 rounded-sm border px-2 font-mono text-[10px] uppercase leading-4 tracking-[0.06em] transition-colors hover:border-ink/30 sm:max-w-[220px]",
                    cloudChipTone,
                  )}
                >
                  {status || cloud.isLoading || cloud.isError ? <Cloud className="h-3 w-3 shrink-0" aria-hidden="true" /> : <HardDrive className="h-3 w-3 shrink-0" aria-hidden="true" />}
                  <span className="truncate">{cloudLabel}</span>
                </Link>
              </TooltipTrigger>
              <TooltipContent>{remote ?? cloudLabel}</TooltipContent>
            </Tooltip>
            <div className="ml-auto flex items-center gap-1.5">
              <ThemeToggle />
              <Button
                variant="primary"
                onClick={() => sync.mutate()}
                disabled={sync.isPending}
                aria-label="Sync now"
                title="Sync now"
              >
                <RefreshCw className={cn("h-3.5 w-3.5", sync.isPending && "animate-spin")} aria-hidden="true" />
                <span className="hidden sm:inline">Sync</span>
              </Button>
            </div>
          </div>
          <nav className="flex h-10 items-center gap-1 overflow-x-auto border-t border-rule px-2 md:hidden" aria-label="Mobile navigation">
            {nav.map((item) => {
              const active = isActive(pathname, item.href);
              const Icon = item.icon;
              return (
                <Tooltip key={item.href}>
                  <TooltipTrigger asChild>
                    <Link
                      href={item.href}
                      aria-label={item.label}
                      aria-current={active ? "page" : undefined}
                      className={cn(
                        "grid h-8 w-9 shrink-0 place-items-center rounded-sm",
                        active ? "bg-ink text-paper" : "text-muted hover:text-ink",
                      )}
                    >
                      <Icon className="h-4 w-4" />
                    </Link>
                  </TooltipTrigger>
                  <TooltipContent>{item.label}</TooltipContent>
                </Tooltip>
              );
            })}
          </nav>
        </header>
        <main id="main-content" tabIndex={-1} className="scroll-pane mx-auto min-h-0 w-full max-w-[1500px] flex-1 overflow-x-hidden overflow-y-auto p-3 outline-none md:p-4">{children}</main>
      </div>
    </div>
  );
}
