import { describe, expect, it } from "vitest";
import { bundledToggle } from "./bundledSkills";
import type { PackLibrary } from "../types";

const library = (choices: PackLibrary["choices"]): PackLibrary => ({ folder: "~/packs", packs: [], skills: [], ignored: [], choices });

describe("bundledToggle", () => {
  it("splits the bundled names by whether they are on", () => {
    expect(bundledToggle(["tdd", "diagnose", "retro"], ["retro"], null)).toEqual({
      names: ["diagnose", "retro", "tdd"],
      enabled: ["diagnose", "tdd"],
      disabled: ["retro"],
    });
  });

  it("leaves out a name a pack skill stands in for, but not a choice that changes nothing now", () => {
    const packs = library([
      { name: "tdd", pack: "mine", in_use: true },
      { name: "diagnose", pack: "gone", in_use: false },
    ]);
    expect(bundledToggle(["tdd", "diagnose"], ["tdd"], packs)).toEqual({ names: ["diagnose"], enabled: ["diagnose"], disabled: [] });
  });

  it("ignores a disabled name the bundle does not ship", () => {
    expect(bundledToggle(["tdd"], ["my-checklist"], null)).toEqual({ names: ["tdd"], enabled: ["tdd"], disabled: [] });
  });
});
