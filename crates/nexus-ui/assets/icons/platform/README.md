# Platform icons

Brand glyphs in this directory are individual SVGs from
[Simple Icons](https://simpleicons.org/) (CC0 1.0), normalized to a white fill so the UI can
tint them on an Oklab gradient tile. `server.svg` and `windows.svg` are local drawings because
Simple Icons does not ship those marks.

No icon-font or icon-pack dependency is added: the files are small, compiled in with
`include_bytes!`, and only the glyphs actually used are shipped.
