/**
 * Windowed list rendering.
 *
 * The Installed view holds two thousand rows and every one of them has a tier chip, a
 * size and a version. Rendering all of it costs about a second of layout on first paint in
 * WebKitGTK, and every filter keystroke pays it again. This renders only what is on
 * screen plus a small margin.
 *
 * Hand-rolled rather than pulling in a virtualisation library: the requirement here is
 * fixed-height rows in a single scroll container, which is the trivial case, and a
 * dependency would be several times this much code for features the app does not use.
 */

import { useCallback, useLayoutEffect, useRef, useState } from "react";

export interface Window {
  /** Index of the first row to render. */
  start: number;
  /** Index one past the last row to render. */
  end: number;
  /** Height of the full list, so the scrollbar reflects all rows and not just rendered ones. */
  totalHeight: number;
  /** Vertical offset for the rendered slice. */
  offsetY: number;
}

/**
 * @param count  total number of rows
 * @param rowHeight  fixed row height in pixels; must match the CSS
 * @param overscan  extra rows above and below the viewport, to cover fast scrolling
 */
export function useVirtualList(count: number, rowHeight: number, overscan = 8) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(0);

  const onScroll = useCallback(() => {
    if (ref.current) setScrollTop(ref.current.scrollTop);
  }, []);

  // Measure with a ResizeObserver rather than on window resize: the container also
  // changes height when the detail panel opens beside it.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setViewportHeight(el.clientHeight));
    observer.observe(el);
    setViewportHeight(el.clientHeight);
    return () => observer.disconnect();
  }, []);

  const visible = Math.ceil(viewportHeight / rowHeight);
  const start = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  // Before the first measurement viewportHeight is 0, which would render nothing at all.
  // Render a screenful blind so the first paint is not empty.
  const end = Math.min(count, viewportHeight === 0 ? 30 : start + visible + overscan * 2);

  const window: Window = {
    start,
    end,
    totalHeight: count * rowHeight,
    offsetY: start * rowHeight,
  };

  return { ref, onScroll, window };
}
