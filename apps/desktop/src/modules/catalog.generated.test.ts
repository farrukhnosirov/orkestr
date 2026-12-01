// The UI's copy of the module catalogue (ids, RPC areas, single methods)
// must match the core's catalogue, exported by
// `cargo test -p orkestr-protocol export_bindings` to
// packages/protocol/src/generated/moduleCatalog.json.
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { AREA_MODULES, BUILTIN_MODULE_IDS, METHOD_MODULES, moduleOfMethod } from "./catalog";

interface CatalogModule {
  id: string;
  areas: string[];
  methods: string[];
  requires: string[];
  defaultEnabled: boolean;
}

interface Catalog {
  version: number;
  coreAreas: string[];
  modules: CatalogModule[];
}

const catalog = JSON.parse(
  readFileSync(join(process.cwd(), "../../packages/protocol/src/generated/moduleCatalog.json"), "utf8"),
) as Catalog;

describe("module catalogue vs the core (moduleCatalog.json)", () => {
  it("has the same built-in module ids in the same order", () => {
    expect([...BUILTIN_MODULE_IDS]).toEqual(catalog.modules.map((m) => m.id));
  });

  it("maps exactly the core's module areas", () => {
    const want: Record<string, string> = {};
    for (const m of catalog.modules) for (const a of m.areas) want[a] = m.id;
    expect({ ...AREA_MODULES }).toEqual(want);
    for (const a of catalog.coreAreas) expect(AREA_MODULES[a], a).toBeUndefined();
  });

  it("maps exactly the core's single module methods", () => {
    const want: Record<string, string> = {};
    for (const m of catalog.modules) for (const meth of m.methods) want[meth] = m.id;
    expect({ ...METHOD_MODULES }).toEqual(want);
    for (const [meth, id] of Object.entries(want)) expect(moduleOfMethod(meth), meth).toBe(id);
  });
});
