# Sprite notice

The images under `assets/sprites/` are the property of Hypergryph / Gryphline (Arknights: Endfield).
They were extracted from the game by third parties, are used here for non-commercial fan use only, and are
**excluded from the MPL-2.0 licence** that covers the rest of this repository.

- Layout: `items/<icon key>.webp` (the `icon` of an item in `data/catalog.json`, shared by items with the same picture), `buildings/<facility id>.webp` (one per facility; a solid/fluid variant resolves to it through `Catalog::variants(id)[0]`) `blueprint/<name>.webp` (protogrid's generated belt and pipe tiles), `composed/<building id>.webp` (one image per building variant: body and port pieces, made from the game's blueprint pieces and recoloured to the app's dark palette, 64 px per tile, canonical rotation), `glyphs/<building id>.webp` (the building's panel icon as a grey glyph on a square of its footprint's short edge, drawn upright), `marks/<name>.webp` (the swap mark of an item badge and the 128 px port chevrons), `zones/<kind>.webp` (the game's array zone art, one per formation kind, 64 px per tile) and `icons/<role>.webp` (the game's machine-state badges as white masks on a 32 px square, tinted at draw time). Items and buildings are 64 px; every sprite is lossless WebP.
- Provenance and the ids without an icon: `sources.json`. Regenerate with `just sprites`.
