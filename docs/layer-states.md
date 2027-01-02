# Layer states

A layer state stores the selected layer properties, the restoring mask, the current layer, and its description. DXF/DWG files keep layer states through the drawing's native layer-state records. For exchanging named states separately, CADCraft provides a bounded JSON interchange format.

## Commands

`layerstatesmanager` accepts these actions:

- `list`: list saved state names, masks, layer counts, and current-layer names.
- `save` (or `export`): export all saved states; pass `name` to export one. Without `path`, the command returns UTF-8 JSON in `text`. On desktop, pass `path` to write atomically.
- `load` (or `import`): import from `text`, or from `path` on desktop. The default `mode` is `merge`, replacing same-named states case-insensitively and appending new ones. `mode: "replace"` replaces the drawing's complete saved-state list.

The interactive `-LAYER stAte Import` option asks for a file path; `EXport` first asks for the saved state name, then the file path. Both use this manager on desktop. A `.las` extension selects native AutoCAD format; other extensions default to CADCraft JSON. On WebAssembly, pass text to `load` and omit `path` from `save`; set `format: "las"` for native text exchange.

The Layer Properties Manager offers **Import JSON** / **Export JSON** for the CADCraft backup format and **Import LAS** / **Export LAS** for native AutoCAD exchange. These open a responsive text panel: paste or copy the selected format's text. LAS export uses the selected saved state; JSON export includes all states. This works in the browser and on touch devices without a filesystem picker.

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

## Native AutoCAD .las exchange

CADCraft can now import and export the text-based AutoCAD Layer States Manager format (.las), separately from the CADCraft JSON format.

- One saved state is stored per .las file. Use `layerstatesmanager` with `format: "las"`; for export, pass `name` to choose one state.
- Desktop commands infer the format from a `.las` filename. Browser commands accept/present the text and can set `format: "las"` explicitly.
- The Layer Properties Manager provides **Import LAS** and **Export LAS** for the selected state.
- The reader supports the community-documented legacy group-code layout, including group-0 record terminators, files that omit group 440, ACI and true-colour values, lineweight, linetype, plot style and recognized transparency values. The legacy group-90 mapping is provisional: bit 1 off, bit 2 frozen, bit 4 locked, bit 8 plot, bit 16 new-viewport freeze. Bit 32 (freeze in all viewports) and later bits are rejected because `LayerState` does not represent them.
- The parser is bounded to 4 MiB and 4,096 layers. It rejects point-cloud LAS files, unknown layer groups, unverified nonzero group-290 header values and colour-book records rather than silently discarding information.

The .las format is not a formally published interchange specification. Regression tests include a three-layer community-posted AutoCAD 2016 sample. Community reverse-engineering reports that AutoCAD 2018 changed the layout and that per-layer records can vary, including xref overrides. This implementation deliberately limits itself to a legacy record shape and refuses unknown records/flags rather than silently discarding them. It has not yet been checked against actual AutoCAD 2018+ exports or xref-override fixtures, so broad version compatibility is not claimed.

## Compatibility note

The JSON interchange file is CADCraft's own documented format (suggested extension: `.ccstate.json`); it is not an Autodesk text `.las` layer-state file or a binary LAS point-cloud file. DXF/DWG remain the route for preserving layer states inside drawing files.
