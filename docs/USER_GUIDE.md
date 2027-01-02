# Sonic Rush Modding Tool user guide

[Project and setup](../README.md) · [Model conversion and Blender](MODELS.md)

Use this desktop app to make a Format 1 resource mod or a Format 2 gameplay mod for the Sonic Rush PC and Android Port. The same ZIP works with both launchers. You can create a project, tune gameplay rules, edit a palette and build a ZIP without installing Blender.

## Try a first mod

This example changes one color on Sonic's shoes. It leaves the base game files untouched.

1. In the port launcher, import your own copy of Sonic Rush. Find the resulting `disc` folder containing `player/son.dcm` or `data.pak`.
2. In **Project**, enter a name such as **Gold Shoes**. The tool suggests `gold-shoes` as the mod ID. Choose **Create project** and pick a parent folder for your work. Keep it separate from the game and the launcher's installed mods.
3. Select **Game data → Select disc** and choose the game's converted `disc` folder. The tool remembers this location.
4. In **Colors**, enter `player/son.dcm` and click **From game**. Choose the shoe texture, then click a red pixel or a red swatch.
5. Click the color sample beside **Apply color**, pick a new color and press **Apply color**. Repeat for other shades if needed.
6. Keep **Output path in project** set to `player/son.dcm`. Click **Save to project**. This writes a complete model containing the edited texture to your project.
7. Open **Files** and click **Preview** beside the model. Select **Game clips**, choose a walk clip and press **Play**.
8. Click **Validate**, then **Build ZIP**. Save the ZIP outside the project's `disc` folder. In the port launcher, open **Mods**, install the ZIP, enable the mod and turn off **Play without mods**. Test it in a stage.

A model recolor and a character replacement can both target `player/son.dcm`. The game can only use one copy of that file. To recolor a custom character, start from its project file in **Files → Colors**.

## Project folders

A project is a regular folder. **Open** expects the folder containing `mod.ini`. **Show folder** opens it in the file manager. Use a separate working copy for edits. The tool rejects launcher-managed folders marked with `.sr-installed`.

```text
gold-shoes/
  mod.ini
  disc/
    player/
      son.dcm
```

**Project → Save changes** updates `mod.ini`. Keep the same ID between versions so the launcher recognizes updates. Changing the ID in the editor leaves the working folder name unchanged.

| Field | Format |
| --- | --- |
| Mod name | One line, up to 127 UTF-8 bytes |
| Mod ID | 1–63 lowercase ASCII letters, digits, dots, underscores or hyphens. Begin with a letter or digit. Avoid trailing dots, reserved device names and `enabled.txt`. |
| Author | Optional, up to 127 UTF-8 bytes |
| Version | One line, up to 63 UTF-8 bytes. A new project starts at `1.0.0`. |
| Description | Optional, up to 511 UTF-8 bytes |

**Files → Add file** copies a single prepared asset. Enter the target relative to `disc/`, such as `player/blz.dcm`. Use forward slashes. Preserve the spelling and case of the original path, especially for resources stored in `data.pak`. When the source path already contains a `disc` folder, check the suggested target before accepting.

You can also copy replacement folders directly into the project's `disc` directory. Use **Refresh** after external edits. **Remove** deletes the selected project file after confirmation. Keep source models, layered artwork and reference files outside `disc/`.

## Model preview

**Models → Preview** can load a game model, an external **Open DCM** file or a replacement from **Files → Preview**. The preview needs WebGL 2. Drag to rotate, scroll to zoom and use **Reset view** to reframe the model. **Textures** opens the model in Colors.

- **Game clips** reads `player/son.dca` for a 36-joint Sonic or Blaze body. The ball and spin forms have different skeletons.
- **Open DCA** loads a joint animation set for the current skeleton. Joint order must match. The same joint count alone cannot establish compatibility.
- Pick a clip to load its first frame. **Play** loops the clip at 60 samples per second. Drag the slider to pause and inspect a frame. Choose **Bind pose** to see the unanimated mesh.

The viewer reads DCM versions 1 and 2 and DCA v1 joint clips. It uses simplified lighting and the model's default draw visibility. Material animation, dynamic visibility, camera-facing effects and gameplay timing can look different in a stage. Check the result in the port before sharing.

## Blender and custom characters

1. In **Blender**, verify the detected executable or choose **Browse** and select `blender.exe` from Blender 4.2 or newer.
2. To use the sidebar, close Blender and choose **Install**. Restart Blender. In **Edit → Preferences → Add-ons**, search for **Sonic Rush** and enable it once. Press **N** in the 3D Viewport to find **Rush**. The desktop converter works without the sidebar.
3. In **Models → Convert**, browse for a trusted FBX, GLB, glTF or BLEND file. Keep its external textures and buffers available.
4. Choose **Template and output path**. For example, `player/son.dcm` takes the body skeleton from the game and writes the replacement to that path in your project. Start with **Auto** and **256 px**. For a manually aligned mesh, use **Exact**. Add a joint map JSON if needed.
5. Select **Convert model**. Review the conversion report and inspect the result in motion. A high number of transferred weights warrants special attention to elbows, hands, knees and shoes.

See [Model conversion and Blender](MODELS.md) for scene orientation, bone IDs, texture preparation, mesh limits and the optional JSON map.

## Textures and palettes

**Open texture** and **Open palette** use local files. **From game** takes a path relative to the selected game `disc` folder. **Files → Colors** starts from your current replacement. All edits remain in memory until you click **Save to project**.

| Input | What you can edit |
| --- | --- |
| `.dcm` | Embedded ARGB1555, RGB565 and ARGB4444 textures. Choose an image from the list. Saving writes the whole model. |
| `.argb1555` | A raw 16-bit atlas. Select the correct dimensions if the first preview looks scrambled. The file has no size header. |
| DCPL v1 `palettes.bin` | One 16-color palette at a time. Slot zero stays reserved for transparency. A file with no palette entries has nothing to edit here. |

For textures, the swatches show up to 16 common visible colors. Click the image to pick a less common color. **Apply color** changes every matching visible RGB value in the selected texture while preserving alpha. For a palette, it changes only the selected entry.

**Export PNG** saves the selected image for editing elsewhere. **Replace PNG** requires the same pixel dimensions. A palette uses a 16 × 1 image. The tool quantizes imported pixels to the original format, so RGB565 drops alpha and ARGB1555 stores one transparency bit. PNG exports are limited to 16 MiB.

**Reset edits** discards all pending changes in the current file. Check the output path before saving. An existing project file prompts for confirmation. The original converted game assets remain separate.

## Gameplay rules (Format 2)

Open **Gameplay** to enable runtime tweaks without replacing files in `disc/`:

- **Super Forms** — toggle Super Sonic / Burning Blaze, require a cleared save, allow bosses, toggle invincibility, choose the trigger (`any`, `select`, or `lr`), and tune ring cost (`1–999`), drain frames (`15–600`), speed multiplier (`100–200%`), and jump multiplier (`100–160%`).
- **Modern Moveset** — toggle **Air Boost**, **Homing Rush**, and **Stomp**.
- **Quality of Life** — toggle **Special Stage Retry**.
- **Physics Tuning** — scale top speed, acceleration, and jump height (`50–200%`).

Click **Save gameplay** to write `mod.ini`. When at least one gameplay rule is active, the editor exports **Format 2** (with `[SuperForm]`, `[Moveset]`, `[QoL]`, and `[Physics]` sections as needed) and allows gameplay-only mods with no `disc/` files. Pure asset mods with all rules disabled still export as **Format 1**.

## Validate, package and test

The tool checks package structure, paths, size limits and selected special files. It cannot prove that a replacement matches its intended model, animation or stage.

- Format 1 mods must include at least one replacement in `disc/`. Format 2 mods may omit `disc/` when at least one gameplay rule is enabled. Each file can be up to 128 MiB. The combined uncompressed payload including `mod.ini` can be up to 512 MiB.
- The project may contain up to 8,190 files and directories under `disc/`. Paths there allow up to 31 components. Keep the full archive path under 512 UTF-8 bytes.
- Use supported game resource paths. Duplicate paths differing only in ASCII letter case, links, junctions and unsafe filenames are rejected.
- Save pending changes before validation or packaging. The ZIP contains `mod.ini` at the root and the replacement files under `disc/`. Keep the ZIP intact for installation.
- Test first with other mods disabled. Check the same ZIP on PC and Android, then test any combinations you want to support. Only share assets you have permission to distribute.

## Shortcuts

| Key | Action |
| --- | --- |
| Ctrl+N | Start a new project |
| Ctrl+O | Open an existing project folder |
| Ctrl+S | Save pending edits in Colors or Gameplay, otherwise save project details |
| Ctrl+B | Build a ZIP |
| F1 | Open the online guide |

The **Guide** button opens this page on GitHub. For an offline copy, save the page or open `docs/USER_GUIDE.md` in the source download.
