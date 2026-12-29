# Model conversion and Blender

Use a converted game folder from **your own copy** of Sonic Rush. Model conversion runs locally with Blender. Keep the original game folder separate from the mod project. Only package assets you have permission to distribute.

## First conversion

1. In the port launcher, import your game and locate the resulting `disc` folder. It contains `player/son.dcm`.
2. In Sonic Rush Modding Tool, open or create a mod project, select the converted game folder and choose the Blender executable under **Blender**. Blender 4.5 LTS is the tested version. The add-on declares Blender 4.2 as its minimum.
3. Under **Models → Convert**, choose a trusted `.blend`, `.fbx`, `.glb` or `.gltf` file. Keep external textures and glTF buffers with the file. Remove stage geometry, cameras used as mesh proxies, test objects and alternate costumes from the export.
4. Choose the target from the table, start with **Auto** and **256 px**, then select **Convert model**. Read the warnings. The tool uses the original DCM as the skeleton template and writes a replacement in your project.
5. Open the generated DCM in **Models → Preview**. Check running, jumping and turning using a compatible game animation. Then validate and build the mod ZIP. Test the ZIP in the port with other model replacements disabled.

| Target relative to `disc` | Role | Joints |
| --- | --- | ---: |
| `player/son.dcm` | Sonic body | 36 |
| `player/son_ball.dcm` | Sonic ball | 21 |
| `player/blz.dcm` | Blaze body | 36 |
| `player/blz_spin.dcm` | Blaze spin | 7 |

Each form uses its own template. Replacing the body leaves the ball or spin unchanged. The port still reads its original animation clips. The converter writes geometry, weights and materials into a DCM. It does not replace animation files, game logic, portraits or HUD icons.

## Prepare the scene

- Face **−Y**, with **+Z up** and the character's left hand toward **+X** in Blender. Use a straight rest pose with arms extended, close to the reference shape. The converter evaluates armatures in their rest position, so a temporary Pose Mode edit will disappear.
- **Auto** fits the visible mesh height uniformly to the reference. It centers the model and keeps a body rig's forward origin when its bounds straddle that plane. **Exact** preserves world coordinates and object transforms. Use Exact after manually aligning elbows, feet and hips to the reference.
- The desktop converter uses visible renderable meshes in the active scene. It skips effect-only meshes built from emission and transparent shaders. The Blender panel exports your selected meshes and automatically excludes generated reference objects.
- Prefer a single image connected to **Principled BSDF → Base Color** and a UV map marked for rendering. Pack the image in your blend or keep its file available. Simple diffuse colors, the active vertex color layer and static shading are supported. A recognizable albedo image can be used from more complex shader graphs, with a warning. Bake complex effects into opaque color maps first.
- Textures use square RGB565 images at the selected resolution. The converter bakes straight alpha over black for images with fully transparent and opaque regions. It does not reproduce arbitrary shader nodes, animated UVs, normal maps, transparency or shape-key animations. With textures off, only solid and vertex colors remain. Start with 128 or 256 px for mobile tests.
- Aim below 12,000 triangles for the whole replacement. The default converter reduces larger scenes on temporary copies. It keeps small details where possible. Inspect hands and seams after reduction. The format used here allows at most 21,845 exported triangles, 256 materials, 64 textures and 256 skin palette entries. A target of 0 in Blender disables reduction.

## Blender sidebar

The desktop converter can run without installing the sidebar.

1. Close Blender. In **Blender → Install**, install the add-on for the selected Blender version. Alternatively, in Blender choose **Edit → Preferences → Add-ons → Install from Disk** and select [sonic_rush.py](../blender/sonic_rush.py).
2. Open Blender, search for **Sonic Rush** under **Edit → Preferences → Add-ons** and enable it. Open a 3D Viewport, press **N** and choose **Rush**. Use Object Mode.
3. Set **Template** to the original player DCM. **Load Reference** adds a poseable wireframe with indexed bones. Align your mesh in world space. For precise skinning, use vertex groups named after the reference bones.
4. Select your own meshes and choose **Preview Selection**. This runs the same export into a temporary file and reads back the result as a solid, poseable mesh. Select its rig in Pose Mode to inspect joints. The preview shows geometry and skinning. Use the desktop viewer for textures and animation clips.
5. Delete preview collections when finished. They are excluded from conversion but become part of your Blender scene if saved. Keep original reference geometry private.
6. Set **Output** to the corresponding file under the project's `disc/player` directory. Use **Export Selection**. Replacing an existing output requires the checkbox in the sidebar. The exporter refuses to write over the template.

The installer writes only `scripts/addons/sonic_rush.py` in Blender's user scripts directory. It does not save user preferences or enable the add-on automatically. A conflicting script or package with the same name stops installation. Disable and remove the add-on through Blender's preferences to uninstall it.

## Joint assignment

The converter copies the template's original joint records and evaluation order. It calculates inverse bind matrices and uses at most the two strongest mapped influences per vertex, renormalized after combining groups. Weights are quantized to sixteenths and coarsened only when necessary to fit the palette. Original game animations can therefore address the same joints. A compatible skeleton does not guarantee perfect proportions.

The priority is an explicit JSON entry, then a group such as `Rush_26`, then common humanoid names on the standard body templates. An unassigned vertex receives weights from the closest vertex of the reference surface. A high transfer count can be fine for a rigid accessory but merits inspection on limbs.

| Body area | Left | Right |
| --- | ---: | ---: |
| Thigh | 12 | 16 |
| Knee or calf | 13 | 17 |
| Foot | 14 | 18 |
| Toe | 15 | 19 |
| Upper arm | 24 | 28 |
| Elbow or forearm | 25 | 29 |
| Hand and fingers | 26 | 30 |

Pelvis is 11, torso is 23 and head is 27. These IDs apply to the original 36-joint body templates. Other forms use their own indexed bones. In the panel, select a reference rig and inspect its `Rush_XX` bones before assigning groups.

### Optional JSON joint map

Supply a UTF-8 JSON object. Keys are exact, case-sensitive Blender vertex group names and values are zero-based indices into the chosen template. Group names can include spaces, punctuation and armature prefixes.

```json
{
  "Waist": 11,
  "Left sleeve": 24,
  "Right sleeve": 28,
  "Helmet": 27,
  "$exclude_islands": ["Effect_*"],
  "$uv": {
    "Visor": [0.5, 0.5, 0.25, 0.25]
  }
}
```

Both special entries are optional.

- `$exclude_islands` lists group name patterns. The exporter omits entire connected mesh components touched by matching nonzero weights. Use it only for detached parts, such as a spare visor or an effect shell. A group on a welded mesh can remove the entire character.
- `$uv` maps exact material names to `[scaleU, scaleV, offsetU, offsetV]`. The exporter applies `uv * scale + offset` in Blender UV space before flipping V for DCM and disables texture repetition for that material. This can reproduce a static atlas offset from a shader.

If a pose looks wrong, first check orientation and rest pose. Next inspect the unmatched vertex count, the joint IDs and the alignment of the pivots. A flat white or gray model usually means a missing image, an unsupported shader or an untextured FBX. Reconnect the base color and save a packed blend. If the model looks correct in Blender but the wrong texture appears in the game, check which UV map is marked for rendering.

## Command line and integration tests

Run from the tool repository root in PowerShell. Use separate source and output paths. The command writes the requested output atomically and replaces an existing output file.

```powershell
$blender = "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe"
& $blender --background --factory-startup --disable-autoexec --python-exit-code 1 `
  --python .\blender\sonic_rush.py -- `
  --input "D:\Art\runner.glb" --template "D:\Game\disc\player\son.dcm" `
  --output "D:\Mods\runner\disc\player\son.dcm" --fit auto --texture-size 256
```

Additional flags are `--map PATH` and `--target COUNT`. Fit accepts `auto` or `exact`. Texture sizes are `0`, `64`, `128`, `256` and `512`. The installation command uses `-- --install` in place of all conversion arguments. Read the line beginning with `RUSH_RESULT ` as JSON and check both the process exit code and the `ok` field. Blender may print unrelated lines afterward. Errors include an `error` string. Conversion success includes `output`, `triangles`, `joints`, `palette`, `materials`, `textures`, `fallback_vertices` and `warnings`.

Run [the integration suite](../tools/test_blender.py) in a fresh background session.

```powershell
& $blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python .\tools\test_blender.py
```

The suite creates a synthetic template, textured mesh and temporary sources for all four formats. It exercises malformed template rejection, installer conflicts in an isolated directory, joint assignment, UV selection, RGB565 bytes, sidebar operations and round trips. It requires no game assets. For a local compatibility check, compare original and exported joint bytes and order, sample matching animation clips, then inspect motion and material appearance in the running port. Keep local fixtures, extracted game data and generated previews outside version control.
