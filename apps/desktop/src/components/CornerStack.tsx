/**
 * The bottom-right stack of transient cards: session resume, launcher
 * results, the AI UI proposal card and notification toasts share one column
 * so they never overlap each other.
 *
 * Rendered into <body>: the shell (`.app`) is its own stacking context, so a
 * column inside it would always sit under modal dialogs (portaled to <body>)
 * and a click on a toast would land on the dialog's backdrop and close it.
 *
 * The column also moves up while the voice HUD (centered at the bottom)
 * would cover it on a narrow window.
 */
import { type ReactNode, type RefObject, useEffect, useRef } from "react";
import { createPortal } from "react-dom";

const HUD_SELECTOR = ".vx-hud";
const GAP_PX = 8;

/** How far the column must rise to clear `hud` (0 when they do not overlap horizontally). */
export function cornerLift(column: { left: number; right: number; bottom: number }, hud: { left: number; right: number; top: number } | null): number {
  if (!hud) return 0;
  const overlaps = hud.left < column.right && hud.right > column.left;
  return overlaps ? Math.max(0, column.bottom - hud.top + GAP_PX) : 0;
}

function useAvoidVoiceHud(ref: RefObject<HTMLDivElement | null>): void {
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof MutationObserver === "undefined") return;
    // The HUD is a direct child of the shell: watch only that level (cheap),
    // and the HUD's own size while it is shown.
    const host = document.querySelector(".app") ?? document.body;
    let hud: HTMLElement | null = null;
    let frame = 0;
    let ro: ResizeObserver | null = null;
    const update = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        el.style.removeProperty("--ok-corner-lift");
        const lift = cornerLift(el.getBoundingClientRect(), hud?.isConnected ? hud.getBoundingClientRect() : null);
        if (lift > 0) el.style.setProperty("--ok-corner-lift", `${Math.round(lift)}px`);
      });
    };
    const attach = () => {
      const next = host.querySelector<HTMLElement>(`:scope > ${HUD_SELECTOR}`);
      if (next !== hud) {
        ro?.disconnect();
        ro = null;
        hud = next;
        if (hud && typeof ResizeObserver !== "undefined") {
          ro = new ResizeObserver(update);
          ro.observe(hud);
        }
      }
      update();
    };
    const mo = new MutationObserver(attach);
    mo.observe(host, { childList: true });
    window.addEventListener("resize", update);
    attach();
    return () => {
      cancelAnimationFrame(frame);
      mo.disconnect();
      ro?.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [ref]);
}

export function CornerStack({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useAvoidVoiceHud(ref);
  const node = (
    <div ref={ref} className="app__corner">
      {children}
    </div>
  );
  return typeof document === "undefined" ? node : createPortal(node, document.body);
}
