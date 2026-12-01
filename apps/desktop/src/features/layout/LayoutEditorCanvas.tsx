/**
 * Grid + drop-zone hint drawn over the dock while the Layout Editor is open
 * (mounted by the Workspace). Kept apart from the editor sheet, which loads
 * on first open.
 */
import "./layout.css";

import { LayoutTemplate } from "lucide-react";

import { useT } from "../../i18n";

/** Grid + drop-zone hint drawn over the dock while editing (pointer-transparent). */
export function LayoutEditorCanvas() {
  const { t } = useT("layout");
  return (
    <div className="layout-canvas" aria-hidden="true">
      <div className="layout-canvas__grid" />
      <div className="layout-canvas__hint">
        <LayoutTemplate size={13} />
        <span>{t("editor.canvasHint")}</span>
      </div>
    </div>
  );
}
