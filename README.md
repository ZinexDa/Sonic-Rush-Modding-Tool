# Sonic Rush Modding Tool

A Windows desktop editor for the [Sonic Rush PC and Android Port](https://github.com/ZinexDa/Sonic-Rush-PC-and-Android-Port). Make a character recolor, preview an animation, convert a custom mesh or build one mod ZIP for both launchers.

**Development preview.** This repository is private during testing. No releases are published.

[First mod tutorial](docs/USER_GUIDE.md) · [Blender and DCM conversion](docs/MODELS.md) · [Contributor and AI agent notes](AGENTS.md)

## Workflow

1. Use the port launcher to import your copy of the game. In the editor, choose **Select disc** and point to the resulting folder with `player/son.dcm` and `data.pak`.
2. Create a project in its own directory. **Files** lists replacements relative to `disc/`. **Models** previews DCM meshes and DCA clips. **Colors** edits embedded textures, raw ARGB1555 images and DCPL palettes.
3. For a mesh replacement, use **Blender** to install the optional add-on, restart Blender and enable Sonic Rush in **Edit → Preferences → Add-ons**. The editor can also run the converter in background mode without the add-on installed.
4. Save your edits, choose **Validate** and **Build ZIP**. Install the resulting archive in **Mods** on either platform. Enable it, check the load order and test an act in the game.

The editor works with port-native resources. Keep original game files, source art and work in progress outside the project's `disc/` directory. Packaging checks paths, metadata, file types and sizes. A valid package can still contain a model the game cannot draw. Use the in-game result to judge shading and animation.

## Build from source

Use Rust stable with the Windows MSVC toolchain, Visual Studio C++ build tools, Windows SDK and the WebView2 runtime. WebGL 2 is required for model preview. Blender 4.2 or newer is optional for mesh conversion. The tested version is 4.5 LTS.

Run these commands from the repository root.

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --locked
cargo run --manifest-path src-tauri/Cargo.toml --locked
```

The Tauri app embeds the static frontend and the Blender add-on. No development web server or npm installation is needed. A clean checkout uses the bundled fallback art and open font. To use locally exported launcher artwork, copy your port's generated menu PNGs into `web/launcher/` before building. The local icon goes in `src-tauri/icons/launcher.ico`. The repository excludes these generated files, game data and user projects.

## Tests

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked
node tools/test_web.cjs
node tools/test_web.cjs "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
```

The browser test uses synthetic assets and a mock IPC layer. See [AGENTS.md](AGENTS.md) for native launcher and Blender integration tests.

## Credits

Built for the community port maintained by ZinexDa. The bundled pixel font includes its [Open Font License](web/launcher/OFL.txt). Sonic Rush and related game assets belong to their respective owners. This is an independent fan project.
