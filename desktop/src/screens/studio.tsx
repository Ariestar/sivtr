import { StudioWorkbench } from "../studio/studio-workbench";

export function StudioScreen(props: { source?: string }) {
  return <StudioWorkbench source={props.source ?? ""} />;
}
