import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TButton } from "../../ui/TButton";

interface Status {
  builtin: number;
  additional: number;
  revision: number;
  verification_available: boolean;
}

interface Preview {
  token: string;
  current: Status;
  next: Status;
  added: number;
  removed: number;
}

export function SkillDefinitions({ onChanged, checking }: { onChanged: () => void; checking: boolean }) {
  const [status, setStatus] = useState<Status>();
  const [preview, setPreview] = useState<Preview>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const contents = useRef("");

  async function load() {
    setBusy(true);
    setMessage("");
    try {
      setStatus(await invoke<Status>("get_skill_definitions"));
    } catch {
      setMessage("Cannot verify the stored list. Restore the last signed skill-definitions.json in the data folder’s .riggverk directory, then reopen Packs. Uninstall remains available.");
    } finally {
      setBusy(false);
    }
  }

  async function inspect(file: File) {
    setPreview(undefined);
    setMessage("");
    contents.current = "";
    if (!file.size || file.size > 96 * 1024) {
      setMessage("Choose a signed JSON file up to 96 KiB.");
      return;
    }
    setBusy(true);
    try {
      const document = await file.text();
      const verified = await invoke<Preview>("preview_skill_definitions", { document });
      contents.current = document;
      setPreview(verified);
      setStatus(verified.current);
    } catch {
      setMessage("Could not verify a newer signed list. The current definitions are unchanged.");
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (!preview || busy || checking) return;
    setBusy(true);
    try {
      setStatus(await invoke<Status>("apply_skill_definitions", { token: preview.token, document: contents.current }));
      setMessage("Definitions updated. Check installed skills again to see the new results. No skill was changed.");
      onChanged();
    } catch {
      setMessage("Could not apply this list. Check the data folder and preview it again.");
    } finally {
      setBusy(false);
      contents.current = "";
      setPreview(undefined);
    }
  }

  return (
    <details className="lib-definitions" onToggle={event => {
      if (event.currentTarget.open && !status && !busy) void load();
    }}>
      <summary>Signed skill definitions</summary>
      <p className="pack-note">Only exact file hashes can be added. Built-in blocks always apply. No automatic downloads.</p>
      {status && <p>{status.builtin} built in · {status.revision ? `revision ${status.revision} · ${status.additional} additional` : "no additional list"}</p>}
      {status && !status.verification_available && <p>Signature verification is unavailable in this build.</p>}
      <input ref={input} hidden type="file" accept=".json,application/json" aria-label="Signed skill list"
        onChange={event => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) void inspect(file);
        }} />
      <div role="status" aria-label="Definition status">{busy ? "Checking definitions…" : message}</div>
      {preview && <p>Verified revision {preview.next.revision} · {preview.added} added · {preview.removed} removed</p>}
      <div className="tbtn-row">
        {status?.verification_available && <TButton keys={[]} disabled={busy || checking} onClick={() => input.current?.click()}>Choose signed list…</TButton>}
        {preview && <>
          <TButton keys={[]} disabled={busy} onClick={() => { contents.current = ""; setPreview(undefined); }}>Cancel</TButton>
          <TButton keys={[]} disabled={busy || checking} variant="primary" onClick={() => void apply()}>Apply definitions</TButton>
        </>}
      </div>
    </details>
  );
}
