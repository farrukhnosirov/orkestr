/**
 * Human-language texts of an external module's manifest for the install
 * prompt: requested permissions and contribution points (en + ru via i18n).
 */
import type { ModuleManifest, ModulePermission } from "@orkestr/module-sdk";
import { localized } from "@orkestr/module-sdk";

import { currentLanguage, t } from "../i18n";

export interface PermissionText {
  /** What the module may do, in plain words. */
  title: string;
  /** Publisher's reason (shown verbatim). */
  reason: string;
  /** Raw scope (method pattern / event kind) for the curious. */
  scope: string | null;
  /** Needs extra attention (native process, write access). */
  risky: boolean;
}

/** `projects.list` → as is; `layouts.*` → «everything in “layouts”»; `*` → «all events». */
export function scopeText(p: ModulePermission): string {
  const scope = p.scope?.trim() ?? "";
  if (!scope || scope === "*") return p.capability === "events" ? t("modules:install.scope.allEvents") : t("modules:install.scope.any");
  if (scope.endsWith(".*")) return t("modules:install.scope.area", { area: scope.slice(0, -2) });
  return scope;
}

export function permissionText(p: ModulePermission): PermissionText {
  const scope = p.scope?.trim() || null;
  switch (p.capability) {
    case "rpcRead":
      return { title: t("modules:install.perm.rpcRead", { scope: scopeText(p) }), reason: p.reason, scope, risky: false };
    case "rpcWrite":
      return { title: t("modules:install.perm.rpcWrite", { scope: scopeText(p) }), reason: p.reason, scope, risky: true };
    case "events":
      return { title: t("modules:install.perm.events", { scope: scopeText(p) }), reason: p.reason, scope, risky: false };
    case "notifications":
      return { title: t("modules:install.perm.notifications"), reason: p.reason, scope: null, risky: false };
    case "backend":
      return { title: t("modules:install.perm.backend"), reason: p.reason, scope: null, risky: true };
  }
}

export interface ContributionLine {
  kind: "panels" | "commands" | "settings" | "statusBar" | "voiceCommands" | "menus";
  /** «Panels: Hello, Stats». */
  text: string;
}

/** One line per contribution kind the module adds (empty kinds skipped). */
export function contributionLines(m: ModuleManifest, lang: string = currentLanguage()): ContributionLine[] {
  const c = m.contributes;
  const list = (items: string[]) => items.filter(Boolean).join(", ");
  const commandTitle = (id: string) => {
    const cmd = c.commands.find((x) => x.id === id);
    return cmd ? localized(cmd.title, lang) : id;
  };
  const lines: ContributionLine[] = [];
  if (c.panels.length > 0) lines.push({ kind: "panels", text: list(c.panels.map((p) => localized(p.title, lang))) });
  if (c.commands.length > 0) lines.push({ kind: "commands", text: list(c.commands.map((x) => localized(x.title, lang))) });
  if (c.settings.length > 0) lines.push({ kind: "settings", text: list(c.settings.map((s) => localized(s.title, lang))) });
  if (c.statusBar.length > 0) lines.push({ kind: "statusBar", text: list(c.statusBar.map((s) => localized(s.text, lang))) });
  if (c.voiceCommands.length > 0) lines.push({ kind: "voiceCommands", text: list(c.voiceCommands.flatMap((v) => v.phrases.map((p) => `«${p}»`))) });
  if (c.menus.length > 0) lines.push({ kind: "menus", text: list(c.menus.map((x) => commandTitle(x.command))) });
  return lines.map((l) => ({ kind: l.kind, text: `${t(`modules:install.contrib.${l.kind}`)}: ${l.text}` }));
}

/** Fingerprint in groups of four (`ab12 cd34 …`), whatever the input spacing. */
export function groupFingerprint(fp: string): string {
  const compact = fp.replace(/[\s:]+/g, "");
  return (compact.match(/.{1,4}/g) ?? []).join(" ");
}
