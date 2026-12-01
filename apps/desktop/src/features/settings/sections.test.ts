/**
 * Guard: settings sections keep only metadata in the startup bundle. Every
 * registered section component is a React.lazy component (its code loads on
 * first show), and the registry files never import a section body statically.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { registerAssistantFeature } from "../assistant/register";
import { registerCursorFeature } from "../cursor/register";
import { registerJarvisFeature } from "../jarvis/register";
import { registerOrbFeature } from "../orb/register";
import { registerRemoteSyncFeature } from "../remoteSync/register";
import { registerSecurityFeature } from "../security/register";
import { registerThemeFeature } from "../theme/register";
import { orderedSections, settingsSections } from "./sections";

const LAZY = Symbol.for("react.lazy");

describe("lazy settings sections", () => {
  it("registers every section component as React.lazy", () => {
    registerSecurityFeature();
    registerRemoteSyncFeature();
    registerThemeFeature();
    registerAssistantFeature();
    registerJarvisFeature();
    registerCursorFeature();
    registerOrbFeature();
    const ids = orderedSections(settingsSections).map((s) => s.id);
    // The deep-link targets keep their static ids.
    expect(ids).toEqual(expect.arrayContaining(["general", "modules", "providers", "voice", "security", "appearance", "updates", "about"]));
    for (const s of settingsSections) {
      expect((s.component as unknown as { $$typeof: symbol }).$$typeof, s.id).toBe(LAZY);
      // Titles stay static metadata (no section code needed for the nav / search).
      expect(typeof s.title, s.id).toBe("string");
    }
  });

  it("keeps section bodies out of the registry modules (dynamic imports only)", () => {
    // vitest runs from apps/desktop (jsdom: `import.meta.url` is not a file URL).
    const src = (p: string) => readFileSync(join(process.cwd(), "src", p), "utf8");
    const bodies: Array<[file: string, body: string]> = [
      ["features/settings/sections.ts", "./sections/GeneralSection"],
      ["features/settings/sections.ts", "../../modules/ModulesSection"],
      ["features/providers/index.tsx", "./ProvidersSection"],
      ["features/providers/index.tsx", "./ProviderSetup"],
      ["features/voice/index.ts", "./settings/VoiceSection"],
      ["features/security/register.ts", "./PermissionsSettings"],
      ["features/theme/register.ts", "./AppearanceSection"],
    ];
    for (const [file, body] of bodies) {
      const text = src(file);
      expect(text, `${file} → ${body}`).not.toMatch(new RegExp(`^(import|export)[^;]*from "${body.replace(/[./]/g, "\$&")}";`, "m"));
    }
  });
});
