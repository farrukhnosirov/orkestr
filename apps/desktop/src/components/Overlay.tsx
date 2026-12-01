import clsx from "clsx";
import { type ReactNode, useEffect, useRef } from "react";
import { createPortal } from "react-dom";

interface OverlayProps {
  /** Extra classes next to `overlay` (e.g. `overlay--top`). */
  className?: string;
  /** Called on a mouse-down on the backdrop itself (not on the dialog). */
  onDismiss?: () => void;
  /**
   * Called on Escape when the focus is not inside the overlay (so the
   * dialog's own key handler cannot see it). Defaults to `onDismiss`.
   */
  onEscape?: () => void;
  children: ReactNode;
}

const FOCUSABLE =
  'a[href], area[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), iframe, [contenteditable="true"], [tabindex]:not([tabindex="-1"])';

interface OpenOverlay {
  root: HTMLElement;
  escape: () => void;
}

/** Open overlays, oldest first: only the top one traps focus and answers Escape. */
const stack: OpenOverlay[] = [];

/** Key events that arrived while a modal overlay was open (it may close before the event bubbles on). */
const overlayEvents = new WeakSet<Event>();

function markOverlayEvent(e: KeyboardEvent): void {
  if (stack.length > 0) overlayEvents.add(e);
}

/**
 * Whether a key event belongs to a modal overlay: one is open, or was open
 * when the event started (Escape closed it on the way). Other layers (e.g.
 * Settings) leave such keys alone.
 */
export function isOverlayKeyEvent(e: KeyboardEvent): boolean {
  return stack.length > 0 || overlayEvents.has(e);
}

function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => !el.closest("[inert]") && !el.hasAttribute("hidden") && el.getAttribute("aria-hidden") !== "true",
  );
}

function onDocumentKeyDown(e: KeyboardEvent): void {
  const top = stack[stack.length - 1];
  if (!top || e.defaultPrevented) return;
  const active = document.activeElement;
  const inside = active instanceof Node && top.root.contains(active);
  if (e.key === "Escape") {
    // Inside, the dialog's own handler decides (it may not close, e.g. busy).
    if (!inside) {
      e.preventDefault();
      top.escape();
    }
    return;
  }
  if (e.key !== "Tab") return;
  const items = focusables(top.root);
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) {
    e.preventDefault();
    return;
  }
  // Keep Tab / Shift+Tab inside the top overlay: wrap at its edges, pull the
  // focus back in when it escaped (a click on the page behind).
  if (!inside || (e.shiftKey ? active === first : active === last)) {
    e.preventDefault();
    (e.shiftKey ? last : first).focus({ preventScroll: true });
  }
}

/**
 * Full-window modal backdrop. Always rendered into `document.body` through a
 * portal: a dock group (or any panel ancestor) with `backdrop-filter`,
 * `transform` or `filter` becomes the containing block of `position: fixed`
 * descendants, so an inline `.overlay` would be sized to and clipped by its
 * group instead of covering the window. React events still bubble through
 * the React tree, so panel-level handlers keep working.
 *
 * Modal focus for every dialog: the focus moves inside, Tab / Shift+Tab stay
 * inside the top-most overlay, and Escape with the focus outside it reaches
 * `onEscape` (default `onDismiss`).
 */
export function Overlay({ className, onDismiss, onEscape, children }: OverlayProps) {
  const ref = useRef<HTMLDivElement>(null);
  const escapeRef = useRef<() => void>(() => undefined);
  escapeRef.current = () => (onEscape ?? onDismiss)?.();
  // Modal focus: when the dialog did not focus a control itself (autoFocus),
  // move focus into it — otherwise Escape / Tab still go to the page behind
  // (e.g. Escape did not close «Запустить агента» opened from a button).
  // Focus returns to the opener when the overlay closes.
  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!root.contains(document.activeElement)) {
      const target = root.querySelector<HTMLElement>("[role=dialog], [role=alertdialog], dialog, form, section") ?? root;
      if (!target.hasAttribute("tabindex")) target.setAttribute("tabindex", "-1");
      target.focus({ preventScroll: true });
    }
    const entry: OpenOverlay = { root, escape: () => escapeRef.current() };
    stack.push(entry);
    if (stack.length === 1) {
      window.addEventListener("keydown", markOverlayEvent, true);
      document.addEventListener("keydown", onDocumentKeyDown);
    }
    return () => {
      const i = stack.indexOf(entry);
      if (i >= 0) stack.splice(i, 1);
      if (stack.length === 0) {
        window.removeEventListener("keydown", markOverlayEvent, true);
        document.removeEventListener("keydown", onDocumentKeyDown);
      }
      const active = document.activeElement;
      if (opener?.isConnected && (!active || active === document.body || root.contains(active))) opener.focus({ preventScroll: true });
    };
  }, []);
  const node = (
    <div
      ref={ref}
      className={clsx("overlay", className)}
      role="presentation"
      onMouseDown={(e) => {
        if (onDismiss && e.target === e.currentTarget) onDismiss();
      }}
    >
      {children}
    </div>
  );
  return typeof document === "undefined" ? node : createPortal(node, document.body);
}
