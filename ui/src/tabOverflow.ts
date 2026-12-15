// Keeps track of which tabs don't fit in the tab strip, so they can be
// reached from the "all tabs" menu, and keeps the selected tab in view.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type WheelEvent } from "react";

/**
 * `layoutKey` should change whenever tabs are added, removed or renamed.
 * Each tab element needs a `data-tab-id` attribute.
 */
export function useTabOverflow(activeTab: string | null, layoutKey: string) {
  const ref = useRef<HTMLDivElement>(null);
  const [hidden, setHidden] = useState<string[]>([]);

  const measure = useCallback(() => {
    const strip = ref.current;
    if (!strip) return;
    const box = strip.getBoundingClientRect();
    const ids: string[] = [];
    strip.querySelectorAll<HTMLElement>("[data-tab-id]").forEach((tab) => {
      const r = tab.getBoundingClientRect();
      // A tab counts as hidden when any part of it is cut off.
      if (r.left < box.left - 1 || r.right > box.right + 1) ids.push(tab.dataset.tabId!);
    });
    setHidden((prev) => (prev.join("\n") === ids.join("\n") ? prev : ids));
  }, []);

  // The strip changes size with the window; scrolling changes what's visible.
  useEffect(() => {
    const strip = ref.current;
    if (!strip) return;
    const observer = new ResizeObserver(measure);
    observer.observe(strip);
    strip.addEventListener("scroll", measure, { passive: true });
    return () => {
      observer.disconnect();
      strip.removeEventListener("scroll", measure);
    };
  }, [measure]);

  // Once the strip is as wide as it can get, new tabs only change what's inside.
  useLayoutEffect(measure, [measure, layoutKey]);

  // Selecting a tab (from the menu, a shortcut or a new tab) scrolls it into view.
  useEffect(() => {
    if (!activeTab) return;
    ref.current
      ?.querySelector(`[data-tab-id="${CSS.escape(activeTab)}"]`)
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeTab]);

  // A plain mouse wheel scrolls the strip sideways.
  const onWheel = useCallback((e: WheelEvent<HTMLDivElement>) => {
    if (e.deltaY !== 0 && e.deltaX === 0) e.currentTarget.scrollLeft += e.deltaY;
  }, []);

  return { ref, hidden, onWheel };
}
