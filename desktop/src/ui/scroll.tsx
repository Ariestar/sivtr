import type { JSX, ScrollEvent, ScrollRef } from "nsh";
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
  ref?: ScrollRef | ((ref: ScrollRef) => void);
  contentOffset?: { x?: number; y?: number };
  onScroll?: (event: ScrollEvent) => void;
  scrollEventThrottle?: number;
}) {
  return (
    <Scroll
      ref={props.ref}
      horizontal={props.horizontal}
      testID={props.testID}
      class={props.class}
      contentClass={props.contentClass}
      contentOffset={props.contentOffset}
      onScroll={props.onScroll}
      scrollEventThrottle={props.scrollEventThrottle}
    >
      {props.children}
    </Scroll>
  );
}
