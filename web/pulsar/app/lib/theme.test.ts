import { describe, expect, test } from "bun:test";
import { computeBrandPalette, DEFAULT_ORBIT_THEME } from "./orbitTheme";
import { getTheme, isDarkEffective } from "./theme";

describe("theme helpers", () => {
  test("returns explicit light and dark decisions cleanly without window", () => {
    expect(getTheme()).toBe("auto");
    expect(isDarkEffective("dark")).toBe(true);
    expect(isDarkEffective("light")).toBe(false);
    expect(isDarkEffective("auto")).toBe(false);
  });

  test("defaults Pulsar to Pulsar Cobalt (#3B7AF5) matching its logo", () => {
    expect(DEFAULT_ORBIT_THEME).toEqual({
      preset: "pulsar-cobalt",
      mode: "auto",
      primary: "#3B7AF5",
      surface: "",
      radius: "md",
    });
    expect(computeBrandPalette("#3B7AF5", false)["--blue-9"]).toBe("59 122 245");
    expect(computeBrandPalette("#3B7AF5", true)["--blue-9"]).toBe("59 122 245");
  });
});
