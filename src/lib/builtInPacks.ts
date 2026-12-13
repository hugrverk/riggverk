import catalog from "./skillPackages.json";

export const optionalSkills = new Set(catalog.flatMap(pack =>
  pack.groups.filter(group => "optional" in group && group.optional).flatMap(group => group.skills),
));

/** Keep personal replacements out of every preset. Future unclassified skills remain visible in Base. */
export function builtInPacks(bundled: readonly string[]) {
  const available = new Set(bundled);
  const known = new Set(catalog.flatMap(pack => pack.groups.flatMap(group => group.skills)));
  return catalog.map(pack => {
    const groups = pack.groups.map(group => ({
      label: group.label,
      skills: group.skills.filter(name => available.has(name)),
    })).filter(group => group.skills.length);
    if (pack.id === "base") {
      const other = bundled.filter(name => !known.has(name));
      if (other.length) groups.push({ label: "Other", skills: other });
    }
    return { ...pack, groups, names: groups.flatMap(group => group.skills) };
  });
}

/** Compare exact bundled names. The same count can represent different choices. */
export function packPresets(all: string[], selected: ReadonlySet<string>) {
  const builtIns = builtInPacks(all);
  const base = builtIns.find(pack => pack.id === "base")!.names;
  const standard = all.filter(name => !optionalSkills.has(name));
  const presets = [
    { label: "Base only", skills: base },
    { label: "Standard", skills: standard },
    { label: "All bundled", skills: all },
  ].map(preset => ({
    ...preset,
    active: preset.skills.length === selected.size && preset.skills.every(name => selected.has(name)),
  }));
  const label = presets.find(preset => preset.active)?.label ?? "Custom";
  return { builtIns, standard, presets, label };
}
