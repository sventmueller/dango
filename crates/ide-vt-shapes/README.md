# ide-vt-shapes

What a program sends a terminal to draw beyond text and pictures, read from untrusted bytes in safe Rust with fixed limits: 3D models (OBJ, STL, binary glTF) with the fields of the Ratty Graphics Protocol, and the vector glyphs of the Glyph Protocol (`vg`, `glyf`, `COLR` v0 and v1) with the registry a session keeps them in. Nothing here knows the screen: `ide-vt` ties models to its rows and answers the program, and hands in the owner's picture decoder and font lookup as closures.

```mermaid
flowchart LR
    vt["ide-vt Terminal"] -->|"25a1 command, covers"| registry["glyph::Registry"]
    registry --> parsers["vg, glyf, colr"]
    registry -->|"the answer, Glossary"| vt
    vt -->|"ratty;g fields"| ratty["ratty: Style, Cameras, Loads"]
    ratty -->|"Registration"| vt
    vt -->|"bytes, decode"| model["model::read: obj, stl, glb"]
    model -->|"Model"| vt
```
