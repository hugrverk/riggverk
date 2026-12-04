import type { PackLibrary } from "../types";

/** The bundled skills one action turns on or off together, split by whether they are on now. */
export interface BundledToggle {
  /** Every bundled skill name the action covers, sorted. */
  names: string[];
  /** Of `names`, the ones that are on. */
  enabled: string[];
  /** Of `names`, the ones that are off. */
  disabled: string[];
}

/**
 * The bundled skill names "Disable all" and "Enable all" act on: every bundled skill, except a name the user gave to a
 * skill of their own pack ("Use mine"). Disabling goes by name, so that name would turn the pack's skill off too, which is
 * not what turning the bundled skills off means.
 */
export function bundledToggle(
  bundled: readonly string[],
  disabled: readonly string[],
  packs: PackLibrary | null | undefined,
): BundledToggle {
  const replaced = new Set((packs?.choices ?? []).filter(choice => choice.in_use).map(choice => choice.name));
  const off = new Set(disabled);
  const names = [...new Set(bundled)].filter(name => !replaced.has(name)).sort();
  return {
    names,
    enabled: names.filter(name => !off.has(name)),
    disabled: names.filter(name => off.has(name)),
  };
}
