/**
 * What an external module asks for and adds, in plain words: the requested
 * permissions (with the publisher's reasons) and the contribution points.
 * Shared by the file install prompt and the marketplace "enable" prompt.
 */
import type { ModuleManifest } from "@orkestr/module-sdk";
import { Badge } from "@orkestr/ui";

import { useT } from "../i18n";
import { moduleName } from "./names";
import { contributionLines, permissionText } from "./permissions";

export function ModuleManifestSummary({ manifest }: { manifest: ModuleManifest }) {
  const { t } = useT("modules");
  const lines = contributionLines(manifest);
  return (
    <>
      <h3 className="mod-install__heading">{t("install.permissions")}</h3>
      {manifest.permissions.length === 0 ? (
        <p className="mp-muted">{t("install.noPermissions")}</p>
      ) : (
        <ul className="mod-install__perms" aria-label={t("install.permissions")}>
          {manifest.permissions.map((p, i) => {
            const text = permissionText(p);
            return (
              <li key={`${p.capability}:${p.scope ?? ""}:${i}`} className={text.risky ? "mod-install__perm mod-install__perm--risky" : "mod-install__perm"}>
                <strong>{text.title}</strong>
                {text.scope && <Badge tone="neutral">{text.scope}</Badge>}
                {text.reason && <span className="mp-muted mod-install__reason">{text.reason}</span>}
              </li>
            );
          })}
        </ul>
      )}
      {manifest.backend && <p className="mod-install__note">{t("install.backendNote")}</p>}

      <h3 className="mod-install__heading">{t("install.contributes")}</h3>
      {lines.length === 0 ? (
        <p className="mp-muted">{t("install.noContributions")}</p>
      ) : (
        <ul className="mod-install__contrib" aria-label={t("install.contributes")}>
          {lines.map((line) => (
            <li key={line.kind}>{line.text}</li>
          ))}
        </ul>
      )}
      {manifest.requires.length > 0 && <p className="mp-muted">{t("section.requires", { list: manifest.requires.map((id) => moduleName(id)).join(", ") })}</p>}
    </>
  );
}
