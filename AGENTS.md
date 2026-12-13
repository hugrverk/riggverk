# Riggverk

## Start here

- Read `docs/MAINTAINING.md` for setup, source files, generators and the full gate.
- Check `docs/WORKSPACE_CONTRACT.md` before changing installation, ownership or recovery.
- Use `docs/APP_RELEASE_SMOKE.md` for desktop checks and `docs/RELEASE.md` for releases.

## Sources

- `src/` contains the React UI. `src-tauri/` contains the Rust backend.
- `resources/default-workspace/` is the canonical bundle. Keep scratch files outside it because the app ships the directory as it exists on disk.
- Edit the inputs in the source table in `docs/MAINTAINING.md` and regenerate their outputs.

## Checks from the repository root

- `npm run typecheck`
- `npm test -- src/hooks/useLibraryController.test.ts src/lib/bundledSkills.test.ts` for bulk skill changes
- `python3 scripts/check-skill-routing.py` for skill routing
- `python3 scripts/generate.py check` for generated files
