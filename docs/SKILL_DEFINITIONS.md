# Preparing a signed list

Only the release maintainer signs a list. A list extends the built-in blocks for skill files. It cannot change checks, run code or trigger an app update.

1. Review the exact file indicators and their evidence. Include only SHA-256 hashes of entire malicious skill files. A script, a name collision, a network reference or a reputation score alone is insufficient.
2. Prepare a UTF-8 JSON file named `definitions.json` with exactly three fields. Use `"format": "riggverk-skill-hashes/v1"`, `"revision": 7` (example) and `"sha256"` with an array of at most 1,024 unique 64-character lowercase hexadecimal hashes, without prefixes. Increment the revision for each list. Keep all supplemental blocks that still apply. An empty array withdraws all supplemental blocks.
3. Sign the exact bytes with the existing Tauri release signer. Use the dedicated version `0.0.<revision>` so a list cannot be mistaken for a newer app package. The app verifies the release public key, the signature over the payload and the signed version in the trusted comment.
4. Package the unchanged payload and its adjacent `.sig` file. Packaging checks structure. It does not authenticate the input.
5. Check on a disposable profile. Confirm the revision, added and removed counts, rejection of a modified copy and rejection of the same revision a second time. No production publishing is part of these commands.

Use the protected release signing environment only after reviewing the data. Keep signing material out of command arguments, output and the repository.

```sh
npm run --silent tauri -- signer sign --app-version 0.0.7 definitions.json
python3 scripts/package-skill-definitions.py definitions.json skill-definitions-7.json
```

Only the resulting envelope goes to users. Open **Library → Packs → Signed skill definitions → Choose signed list…**. Review the counts and select **Apply definitions**. The app rechecks the envelope and updates the list for that data folder. Existing skills stay on disk. Check installed copies separately.

If a stored file is damaged, restore the last verified envelope as `.riggverk/skill-definitions.json` in the data folder while the app is closed. Replacing the folder can reset revision history. Keep a trusted backup. A build without the configured updater key cannot verify external lists.

See [the security model](SECURITY_MODEL.md#signed-additions) for the installation and rollback rules.
