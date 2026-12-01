import type { TFunction } from "i18next";

import { disabledModuleOfCode } from "../core/modules";

/**
 * Translated text of an error code (`errors.<code>`). `module_disabled:<id>`
 * reads "Module “X” is disabled on the computer" with the module's name.
 */
export function errorText(t: TFunction, code: string): string {
  const id = disabledModuleOfCode(code);
  if (id === "") return t("errors.module_disabled_unknown");
  if (id !== null) return t("errors.module_disabled", { name: t(`modules.${id}`, { defaultValue: id }) });
  return t(`errors.${code}`, { defaultValue: t("errors.internal") });
}
