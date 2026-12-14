import { useEffect, useRef } from "react";
import { compareVersions, loadReleaseNotes, releasesSince, type ReleaseNotes } from "../lib/releaseNotes";
import { useShellState } from "../shell/ShellState";
import type { AppSettings } from "../types";

interface WhatsNewOnUpgradeOptions {
  /** The loaded settings; null until they are. */
  settings: AppSettings | null;
  /** Version of this build. */
  appVersion: string;
  /** Records `version` as seen (an autosaved setting). */
  recordVersion: (version: string) => void;
  releases?: readonly ReleaseNotes[];
}

/**
 * First launch after an update: opens the "what's new" overlay once with the notes of the releases since the
 * last seen version, and records this version when it is closed. A fresh install (nothing recorded yet) only
 * records the version. The same or an older version, or no notes for the versions in between, change nothing
 * visible. Decides once per launch, as soon as the settings have loaded.
 */
export function useWhatsNewOnUpgrade({
  settings,
  appVersion,
  recordVersion,
  releases,
}: WhatsNewOnUpgradeOptions): void {
  const { openWhatsNew, notify } = useShellState();
  const decided = useRef(false);

  useEffect(() => {
    if (decided.current || !settings) return;
    const lastSeen = settings.last_seen_version;
    if (!lastSeen) {
      decided.current = true;
      recordVersion(appVersion);
      return;
    }
    const newer = compareVersions(appVersion, lastSeen);
    if (newer === null || newer <= 0) {
      decided.current = true;
      return;
    }
    let active = true;
    const show = (notes: readonly ReleaseNotes[]) => {
      if (!active) return;
      decided.current = true;
      const unseen = releasesSince(notes, lastSeen, appVersion);
      if (unseen.length) openWhatsNew({ releases: unseen, onClose: () => recordVersion(appVersion) });
      else recordVersion(appVersion);
    };
    if (releases) show(releases);
    else void loadReleaseNotes().then(show, () => {
      if (!active) return;
      decided.current = true;
      notify("Could not load release notes. Try :whatsnew.", { tone: "warn" });
    });
    return () => { active = false; };
  }, [settings, appVersion, recordVersion, releases, openWhatsNew, notify]);
}
