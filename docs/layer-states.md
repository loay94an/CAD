# Layer states

A layer state stores the selected layer properties, the restoring mask, the current layer, and its description. DXF/DWG files keep layer states through the drawing's native layer-state records. For exchanging named states separately, CADCraft provides a bounded JSON interchange format.

## Commands

`layerstatesmanager` accepts these actions:

- `list`: list saved state names, masks, layer counts, and current-layer names.
- `save` (or `export`): export all saved states; pass `name` to export one. Without `path`, the command returns UTF-8 JSON in `text`. On desktop, pass `path` to write atomically.
- `load` (or `import`): import from `text`, or from `path` on desktop. The default `mode` is `merge`, replacing same-named states case-insensitively and appending new ones. `mode: "replace"` replaces the drawing's complete saved-state list.

The interactive `-LAYER stAte Import` and `EXport` options ask for a file path and use this manager on desktop. On WebAssembly, pass JSON text to `load` and omit `path` from `save`; the browser command API returns or accepts the text for the host UI to provide file selection and download.

The Layer Properties Manager also offers **Import JSON** and **Export JSON**. These open a responsive text panel: paste a file's JSON to import it, or copy the generated JSON to keep a separate backup. This path works in the browser and on touch devices without a filesystem picker.

## File format

Files are UTF-8 JSON with a version marker:

```json
{
  "cadcraftLayerStateFile": 1,
  "states": [
    {
      "name": "Presentation",
      "layers": [],
      "mask": 2047,
      "current": "0",
      "description": ""
    }
  ]
}
```

The complete `LayerState` and `Layer` fields are serialized, not only the example fields above. Unknown mask bits are preserved. Files larger than 4 MiB, more than 1,024 states, empty/control-character names, and duplicate names (case-insensitive) are refused. AutoCAD-generated anonymous names such as `*A1` are preserved. A newer format version is not silently interpreted.

## Compatibility note

The JSON interchange file is CADCraft's own documented format (suggested extension: `.ccstate.json`); it is not an Autodesk `.las` binary file. DXF/DWG remain the route for preserving layer states inside drawing files.
