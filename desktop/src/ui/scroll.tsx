import type { JSX } from "nsh";
import { Scroll } from "nsh";

/** Vertical page scroller with the console's 12/16px page rhythm. */
export function PageScroll(props: {
  children?: JSX.Element;
  class?: string;
  contentClass?: string;
  testID?: string;
}) {
  return (
    <Scroll
      testID={props.testID}
      class={props.class ?? "min-h-0 flex-1"}
      contentClass={props.contentClass ?? "grow p-3 md:p-4"}
    >
      {props.children}
    </Scroll>
  );
}

/** Horizontal or vertical inline scroller for dense strips and code panes. */
export function ScrollArea(props: {
  children?: JSX.Element;
  horizontal?: boolean;
  class?: string;
  contentClass?: string;
  testID?: string;
}) {
  return (
    <Scroll
      horizontal={props.horizontal}
      testID={props.testID}
      class={props.class}
      contentClass={props.contentClass}
    >
      {props.children}
    </Scroll>
  );
}
