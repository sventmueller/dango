## Terminal
- Programs can show images: the kitty graphics protocol with animations and Unicode placeholders, Sixel and iTerm2 inline images. Tools such as `kitten icat`, `timg`, `chafa` and `img2sixel` work without setup. Image files are decoded in the sandboxed decoder.
- Programs can register their own icons through the Glyph Protocol and place 3D models (OBJ, STL, glTF) in the terminal through the Ratty Graphics Protocol.
- Notifications that programs post with OSC 99, as `kitten notify` does, can have buttons and arrive quietly. A click, the chosen button and the closing go back to the program, so `kitten notify -w` ends.
- Output with many colours is much faster, a long history keeps all of its colours, drawing repeats less work and typing comes first during heavy output.

## AI tab
- Installing an agent from the ACP Registry no longer stalls the AI tab while the download runs: its progress now updates five times a second instead of with every piece read.
