import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

describe("membership PC Vite resolution", () => {
  it("prefers authored TypeScript over stale emitted JavaScript", () => {
    const config = readFileSync(
      resolve(process.cwd(), "apps/sdkwork-membership-pc/vite.config.ts"),
      "utf8",
    );
    const match = config.match(/extensions:\s*\[([^\]]*)\]/u);
    expect(match).not.toBeNull();
    const extensions = (match?.[1] ?? "")
      .split(",")
      .map((value) => value.trim().replace(/^['"]|['"]$/gu, ""));
    const ts = extensions.indexOf(".ts");
    const js = extensions.indexOf(".js");
    expect(ts).toBeGreaterThanOrEqual(0);
    expect(js).toBeGreaterThanOrEqual(0);
    expect(ts).toBeLessThan(js);
  });
});
