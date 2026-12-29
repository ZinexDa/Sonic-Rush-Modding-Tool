# Working on Sonic Rush Modding Tool

This repository contains a separate Tauri 2 desktop editor. Preserve the English UI and local workflow. The repository is public. Keep private fixtures and generated game resources out of Git. Publishing another release or pushing to the game port requires separate user authorization.

## Where to work

| Area | Implementation | Check |
| --- | --- | --- |
| Tauri commands, file choices, app state | `src-tauri/src/main.rs` | Native smoke test with a disposable project |
| Format 1, file validation, SPAK v1, ZIP | `src-tauri/src/project.rs` | `project_tests.rs` and the port's mod CLI |
| Blender process and installer | `src-tauri/src/blender.rs`, `blender/sonic_rush.py` | `blender_tests.rs`, `tools/test_blender.py` |
| State, navigation and editor interactions | `web/app.js`, `web/editors.js`, `web/index.html`, `web/style.css` | `tools/test_web.cjs` and both window sizes |
| DCM, DCA, textures and WebGL | `web/formats.js`, `web/preview.js` | Synthetic codecs, animation playback and an in-game comparison |

Read [the user workflow](docs/USER_GUIDE.md) and [the model format notes](docs/MODELS.md) before changing file semantics. The sibling port's `platform/mods/mod_package.c` and `mod_io.c` define the accepted package format. Keep the Rust allowlist, metadata limits and selector rules aligned. The loader is case-insensitive for loose mods. SPAK hashes the exact disc key.

## Data boundaries

- The converted game directory supplies read-only templates and clips. Project files live in a separate directory with a UTF-8 `mod.ini` and `disc/`. Archive only the manifest and project resources. Never follow project symlinks or junctions. Reject absolute paths, traversal, device names and case collisions.
- Use native file pickers for external sources. The webview can read an explicitly selected file, a relative project key, or a `base:` game key. The `write_file` IPC body is binary and carries its percent-encoded relative path in `x-rush-path`. Validate after decoding. Use same-directory temporary files for replacement.
- Blender runs with factory startup and automatic script execution disabled. The app embeds the single-file Python add-on at compile time. Preserve DCM joint bytes, order and animation compatibility. Parse the `RUSH_RESULT` JSON line even if Blender prints more messages. Automated installers use a temporary Blender profile.
- Keep game dumps, converted files, test models, signatures, tokens, screenshots, local paths and executables out of Git. Avoid including private file paths in diagnostics or docs. Keep the clean-checkout art fallback working.

## Verification

From the repository root, run the following checks in PowerShell.

```powershell
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --manifest-path src-tauri/Cargo.toml --locked
node tools/test_web.cjs
node tools/test_web.cjs "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
$blender = "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe"
& $blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python .\tools\test_blender.py
```

For the optional end-to-end checks, supply local copies of the imported disc, mod CLI and a model you are allowed to use. Replace the example paths. The Blender test also accepts `RUSH_BLENDER_MAP` pointing at a local JSON map.

```powershell
$env:RUSH_TEST_DISC = (Resolve-Path ..\SonicRush\build\disc).Path
$env:RUSH_TEST_MOD_CLI = (Resolve-Path ..\SonicRush\build\pc\srdc_mod_cli.exe).Path
$env:RUSH_BLENDER_EXE = $blender
$env:RUSH_BLENDER_SOURCE = (Resolve-Path .\build\fixture.blend).Path
$env:RUSH_BLENDER_TEMPLATE = Join-Path $env:RUSH_TEST_DISC 'player\son.dcm'
cargo test --manifest-path src-tauri/Cargo.toml --locked -- --include-ignored --test-threads=1
```

Launch the built executable, check Project, Files, Models, Colors, Blender and Guide, then test a saved ZIP in a disposable mods directory. Verify that cancellation and failed conversion preserve the previous project file. Make sure documentation reflects changed UI labels and any limits on the preview.
