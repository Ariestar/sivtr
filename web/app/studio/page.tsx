import { StudioWorkbench } from "@/components/studio-workbench";

export default async function StudioPage({
  searchParams,
}: {
  searchParams: Promise<{ source?: string | string[] }>;
}) {
  const params = await searchParams;
  const source = typeof params.source === "string" ? params.source.trim() : "";
  return <StudioWorkbench source={source} />;
}
