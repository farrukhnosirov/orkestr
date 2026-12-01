/**
 * Themed confirmation for destructive panel actions (delete a package, an
 * extension, cancel a run, cancel a task…). `useConfirm()` returns an
 * awaitable `confirm(request)` plus the dialog element to render; the dialog
 * uses the app's `ActionDialog` (focus trap, Escape cancels) instead of the
 * native `window.confirm`, which ignores the theme and blocks the webview.
 */
import { AlertTriangle } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";

import { ActionDialog } from "../features/files/Dialog";
import { useT } from "../i18n";

export interface ConfirmRequest {
  title: string;
  message?: ReactNode;
  /** Label of the confirming button (e.g. "Delete"). */
  confirmLabel: string;
  /** Label of the dismissing button (default "Cancel"; set it when the action itself is a "cancel"). */
  cancelLabel?: string;
  tone?: "danger" | "warning";
}

interface Pending extends ConfirmRequest {
  resolve: (ok: boolean) => void;
}

export interface Confirm {
  /** Resolves `true` when the user confirms, `false` on Cancel / Escape / unmount. */
  confirm: (request: ConfirmRequest) => Promise<boolean>;
  /** Render this somewhere in the component (it portals to the body). */
  dialog: JSX.Element | null;
}

export function useConfirm(): Confirm {
  const { t } = useT("common");
  const [pending, setPending] = useState<Pending | null>(null);
  const pendingRef = useRef<Pending | null>(null);
  pendingRef.current = pending;

  // A request still open when the owner unmounts counts as "cancel".
  useEffect(() => () => pendingRef.current?.resolve(false), []);

  const confirm = useCallback(
    (request: ConfirmRequest) =>
      new Promise<boolean>((resolve) => {
        pendingRef.current?.resolve(false);
        setPending({ ...request, resolve });
      }),
    [],
  );

  const close = (ok: boolean) => {
    pending?.resolve(ok);
    setPending(null);
  };

  const dialog = pending ? (
    <ActionDialog
      title={pending.title}
      icon={<AlertTriangle size={18} />}
      tone={pending.tone ?? "danger"}
      onCancel={() => close(false)}
      actions={[
        { id: "cancel", label: pending.cancelLabel ?? t("actions.cancel"), variant: "ghost", autoFocus: true, onSelect: () => close(false) },
        { id: "confirm", label: pending.confirmLabel, variant: pending.tone === "warning" ? "primary" : "danger", onSelect: () => close(true) },
      ]}
    >
      {pending.message !== undefined && <p>{pending.message}</p>}
    </ActionDialog>
  ) : null;

  return { confirm, dialog };
}
