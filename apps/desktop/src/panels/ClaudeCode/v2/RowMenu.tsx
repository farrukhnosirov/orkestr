/**
 * «…» actions menu of a chat row (Claude Code and Codex sidebars): a menu
 * button and a menu rendered into `document.body` at fixed coordinates (the
 * chat list scrolls and would clip it). Keyboard: the first item takes the
 * focus, ↑ / ↓ / Home / End move, Esc closes and returns the focus to the
 * button, Tab closes; a click outside, a scroll or a resize closes it too.
 */
import { IconButton } from "@orkestr/ui";
import { MoreHorizontal } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

const GAP = 2;

export interface RowMenuProps {
  /** Accessible name of the button and the menu. */
  label: string;
  /** Menu items (`role="menuitem"` buttons); `close` closes the menu. */
  children: (close: () => void) => ReactNode;
  onOpenChange?: (open: boolean) => void;
}

export function RowMenu({ label, children, onOpenChange }: RowMenuProps) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<CSSProperties | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);

  const toggle = useCallback(
    (next: boolean, focusButton = false) => {
      setOpen(next);
      onOpenChange?.(next);
      if (!next && focusButton) button.current?.focus();
    },
    [onOpenChange],
  );
  const close = useCallback(() => toggle(false), [toggle]);

  useLayoutEffect(() => {
    if (!open) {
      setPos(null);
      return;
    }
    const r = button.current?.getBoundingClientRect();
    const h = menu.current?.offsetHeight ?? 0;
    if (!r) return;
    const below = window.innerHeight - r.bottom - GAP;
    const right = Math.max(GAP, window.innerWidth - r.right);
    setPos(h > below && r.top > below ? { right, bottom: window.innerHeight - r.top + GAP } : { right, top: r.bottom + GAP });
    menu.current?.querySelector<HTMLElement>("[role='menuitem']:not(:disabled)")?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (menu.current?.contains(target) || button.current?.contains(target)) return;
      toggle(false);
    };
    const onScroll = (e: Event) => {
      if (!menu.current?.contains(e.target as Node)) toggle(false);
    };
    const onResize = () => toggle(false);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
    };
  }, [open, toggle]);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const items = [...(menu.current?.querySelectorAll<HTMLElement>("[role='menuitem']:not(:disabled)") ?? [])];
    const at = items.findIndex((el) => el === document.activeElement);
    const go = (i: number) => {
      e.preventDefault();
      items[(i + items.length) % items.length]?.focus();
    };
    switch (e.key) {
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        toggle(false, true);
        break;
      case "Tab":
        toggle(false);
        break;
      case "ArrowDown":
        go(at + 1);
        break;
      case "ArrowUp":
        go(at < 0 ? items.length - 1 : at - 1);
        break;
      case "Home":
        go(0);
        break;
      case "End":
        go(items.length - 1);
        break;
    }
  };

  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        label={label}
        icon={<MoreHorizontal size={14} />}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => toggle(!open)}
      />
      {open &&
        createPortal(
          <div ref={menu} className="cc2-menu" role="menu" aria-label={label} style={pos ?? { visibility: "hidden", top: 0, right: 0 }} onKeyDown={onKeyDown}>
            {children(close)}
          </div>,
          document.body,
        )}
    </>
  );
}
