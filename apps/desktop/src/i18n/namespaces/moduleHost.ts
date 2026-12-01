// Types the `moduleHost` namespace from its English source (see ../i18next.d.ts).
import type en from "../../locales/en/moduleHost.json";

declare module "i18next" {
  interface ResourceNamespaceMap {
    moduleHost: typeof en;
  }
}
