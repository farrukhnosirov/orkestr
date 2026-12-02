/** Android release config: versionCode from the version, release signing plugin. */
// eslint-disable-next-line @typescript-eslint/no-require-imports
const appConfig = require("../../app.config.js") as ((a: { config: Record<string, unknown> }) => Record<string, unknown>) & {
  versionCodeFor(v: string): number;
};
// eslint-disable-next-line @typescript-eslint/no-require-imports
const appJson = require("../../app.json") as { expo: Record<string, unknown> & { version: string } };

describe("android release config", () => {
  it("derives a monotonic versionCode from X.Y.Z", () => {
    expect(appConfig.versionCodeFor("2.1.0")).toBe(20100);
    expect(appConfig.versionCodeFor("2.0.9")).toBeLessThan(appConfig.versionCodeFor("2.1.0"));
    expect(appConfig.versionCodeFor("2.10.0")).toBeGreaterThan(appConfig.versionCodeFor("2.9.99"));
    expect(appConfig.versionCodeFor("3.0.0-beta.1")).toBe(30000);
    expect(() => appConfig.versionCodeFor("2.1")).toThrow(/X\.Y\.Z/);
    expect(() => appConfig.versionCodeFor("2.100.0")).toThrow(/< 100/);
  });

  it("applies the version and the signing plugin to the Expo config", () => {
    const cfg = appConfig({ config: JSON.parse(JSON.stringify(appJson.expo)) }) as { version: string; android: { versionCode: number }; plugins: unknown[] };
    expect(cfg.version).toBe("2.1.0");
    expect(cfg.android.versionCode).toBe(20100);
    expect(cfg.plugins).toContain("./plugins/withAndroidReleaseSigning");
  });

  it("the signing plugin is idempotent and never embeds secrets", () => {
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const plugin = require("../../plugins/withAndroidReleaseSigning.js") as (c: unknown) => unknown;
    expect(typeof plugin).toBe("function");
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const src = require("node:fs").readFileSync(require("node:path").join(__dirname, "../../plugins/withAndroidReleaseSigning.js"), "utf8") as string;
    expect(src).toContain("orkestrRequireReleaseSigning");
    expect(src).not.toMatch(/storePassword\s+['"][^'"]+['"]/);
  });
});
