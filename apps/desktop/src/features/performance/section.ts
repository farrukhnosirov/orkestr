/** Settings → Interface section entry (registered in `settings/sections.ts`). */
import { MonitorSmartphone } from "lucide-react";

import { t } from "../../i18n";
import { lazySection } from "../settings/lazySection";
import type { SettingsSection } from "../settings/sections";
import { VISUAL_SECTION_ID } from "./PerfChip";

export const visualSettingsSection: SettingsSection = {
  id: VISUAL_SECTION_ID,
  get title() {
    return t("performance:sectionTitle");
  },
  icon: MonitorSmartphone,
  order: 10,
  component: lazySection(() => import("./VisualSettings").then((m) => m.VisualSettings)),
};
