// Types the `modules` namespace from its English source (see ../i18next.d.ts).
import type en from "../../locales/en/modules.json";

declare module "i18next" {
  interface ResourceNamespaceMap {
    modules: typeof en;
  }
}
