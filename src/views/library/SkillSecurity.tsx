import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SkillDefinitions } from "./SkillDefinitions";
import { TButton } from "../../ui/TButton";

interface CopyReport {
  path: string;
  findings: string[];
  blocked: boolean;
  different: boolean;
  matches_bundle: boolean;
  incomplete: boolean;
}

interface Inventory {
  copies: CopyReport[];
  skipped: number;
}

function category(copy: CopyReport) {
  if (copy.blocked) return "Blocked by policy";
  if (copy.incomplete) return "Incomplete";
  if (copy.matches_bundle && !copy.different) return "Matches bundle";
  if (copy.different || copy.findings.length) return "Review";
  return "No indicators found";
}

const groups = ["Blocked by policy", "Incomplete", "Review", "No indicators found", "Matches bundle"] as const;

interface SkillSecurityProps {
  onImport?: () => void;
  onDefinitionsChanged?: () => void;
  catalogBusy?: boolean;
}

export function SkillSecurity({ onImport, onDefinitionsChanged, catalogBusy }: SkillSecurityProps) {
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);

  async function check() {
    setPending(true);
    setInventory(null);
    setFailed(false);
    try {
      setInventory(await invoke<Inventory>("get_skill_security"));
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  }

  const results = groups.map(label => ({ label, copies: inventory?.copies.filter(copy => category(copy) === label) ?? [] }))
    .filter(group => group.copies.length);
  return (
    <section className="lib-skill-security" aria-label="Skill security">
      <div className="pack-heading">
        <h3>Skill security</h3>
        <div className="tbtn-row">
          <TButton keys={[]} disabled={pending} onClick={() => void check()}>
            {pending ? "Checking…" : inventory || failed ? "Check again" : "Check installed skills"}
          </TButton>
          {onImport && <TButton keys={[]} variant="primary" onClick={onImport}>Import skills…</TButton>}
        </div>
      </div>
      <p className="pack-note">Riggverk checks skill files before installation. You can also review copies already in client folders.</p>
      <SkillDefinitions checking={pending || !!catalogBusy} onChanged={() => {
        setInventory(null);
        setFailed(false);
        onDefinitionsChanged?.();
      }} />
      <div role="status" aria-label="Installed skill results" aria-atomic="true">
        {pending && "Checking installed copies…"}
        {failed && "Check failed. No results available."}
        {inventory && <>
          <strong>{inventory.copies.length} {inventory.copies.length === 1 ? "copy" : "copies"} found</strong>
          {inventory.skipped > 0 && <span className="lib-security-warning"> · {inventory.skipped} skipped locations or limits reached</span>}
          {results.map(({ label, copies }) => <span key={label}> · {copies.length} {label === "Matches bundle" ? "bundled matches" : label.toLowerCase()}</span>)}
        </>}
      </div>
      {inventory && <>
        <p className="pack-note">Snapshot only. Checks can miss threats. {inventory.copies.some(copy => copy.blocked) && "Blocked files may still be active. Stop using affected skills and inspect their sources."}</p>
        {results.map(({ label, copies }) => (
          <details key={label} open={label === "Blocked by policy" || label === "Incomplete"}>
            <summary>{label} ({copies.length})</summary>
            <ul>
              {copies.map(copy => (
                <li key={copy.path}>
                  <code>{copy.path}</code>
                  {copy.different && <strong>Same SKILL.md, different supporting files or permissions</strong>}
                  {copy.incomplete && <span>Some content could not be checked.</span>}
                  {copy.findings.map(reason => <span key={reason}>{reason}</span>)}
                </li>
              ))}
            </ul>
          </details>
        ))}
      </>}
    </section>
  );
}
