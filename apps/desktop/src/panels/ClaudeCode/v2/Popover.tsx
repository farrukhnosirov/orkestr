/**
 * Small anchored popover of the Claude Code panel (usage details, MCP,
 * context, add folder) and the Codex top bar: opens under its trigger (above
 * it when there is no room below), closes on Esc and on a click outside.
 *
 * The anchor is the element the popover is placed in (`.cc2-anchor`). The
 * popover itself is rendered into `document.body` with fixed coordinates
 * taken from the anchor: the «Возможности» bar scrolls horizontally, and a
 * scroll container clips absolutely positioned children on both axes.
 */
import clsx from "clsx";
import { type CSSProperties, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

export interface PopoverProps {
  open: boolean;
  onClose: () => void;
  /** Accessible name of the dialog. */
  label: string;
  align?: "start" | "end";
  className?: string;
  children: ReactNode;
}

/** Gap between the anchor and the popover, and from the window edges. */
const GAP = 6;
/** Below this much room under the anchor the popover opens above it (if there is more room there). */
const MIN_BELOW = 160;

export function Popover({ open, onClose, label, align = "start", className, children }: PopoverProps) {
  const marker = useRef<HTMLSpanElement>(null);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<CSSProperties | null>(null);

  const place = useCallback(() => {
    const anchor = marker.current?.parentElement;
    if (!anchor) return;
    const r = anchor.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const w = ref.current?.offsetWidth ?? 0;
    const wanted = align === "end" ? r.right - w : r.left;
    const left = Math.max(GAP, Math.min(wanted, vw - w - GAP));
    const below = vh - r.bottom - 2 * GAP;
    const above = r.top - 2 * GAP;
    const cap = vh * 0.6;
    setPos(
      below < MIN_BELOW && above > below
        ? { left, bottom: vh - r.top + GAP, maxHeight: Math.min(cap, above) }
        : { left, top: r.bottom + GAP, maxHeight: Math.max(80, Math.min(cap, below)) },
    );
  }, [align]);

  useLayoutEffect(() => {
    if (!open) {
      setPos(null);
      return;
    }
    place();
    window.addEventListener("resize", place);
    // Any scroll container (the feature bar, the panel) moves the anchor.
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, place]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      const anchor = marker.current?.parentElement;
      if (ref.current?.contains(target) || anchor?.contains(target)) return;
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mousedown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mousedown", onDown);
    };
  }, [open, onClose]);

  if (!open) return null;
  const dialog = (
    <div
      ref={ref}
      role="dialog"
      aria-label={label}
      className={clsx("cc2-pop", align === "end" && "cc2-pop--end", className)}
      style={pos ?? { left: 0, top: 0, visibility: "hidden" }}
    >
      {children}
    </div>
  );
  return (
    <>
      <span ref={marker} hidden />
      {typeof document === "undefined" ? dialog : createPortal(dialog, document.body)}
    </>
  );
}
