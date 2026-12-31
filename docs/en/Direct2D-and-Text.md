# Direct2D and text

Many Windows programs draw with Direct2D and set their text with DirectWrite, Microsoft Office among them. This page describes what NyuOS can do, how we test it and what is still missing.

## In short

- `d2d1.dll` provides Direct2D 1.0. Drawing happens on the processor.
- `dwrite.dll` sets whole paragraphs and draws them through the program.
- NyuOS refuses newer interfaces from `ID2D1Factory1` on with `E_NOINTERFACE`. Programs then take their older path.

## What works

| Area | Scope |
|---|---|
| Targets | windows, device contexts, bitmaps |
| Drawing | areas, lines with stroke styles, gradients, images, clips, layers, rotating and scaling |
| Geometries | rectangles, ellipses, paths, groups, combining, outlines, measurements |
| Paragraphs | line breaking, alignment, justification, trimming, tabs, ranges with their own font, underlines, images inside text |
| Queries | measurements, lines, hit testing with the mouse |
| For programs that set their own paragraphs | `IDWriteTextAnalyzer`: script, writing direction, line breaks, shapes and places of characters |
| GDI | `IDWriteGdiInterop` with its own bitmap |

## Where things are

| Folder | Purpose |
|---|---|
| `os/windows/d2d1` | Direct2D |
| `os/windows/dwrite` | DirectWrite |
| `os/schriftsatz` | line breaking, writing direction and scripts according to Unicode |
| `os/truetype` | outlines of characters, and the rules from `GSUB` and `GPOS` |

## How we test

The checks `direct2d` and `absatz` in `os/windows/pruefung` run on real Windows in the same way. `direct.txt` and `paragraphs.txt` were made there. Error codes and texts must match exactly, measurements to within 0.02. Small differences are allowed at soft edges, and the test names the limit. In NyuOS both run with `python os/run.py --test fremde fremde-32`.

## What is still missing

- Vertical text and the special rules for Indic scripts
- `IDWriteTextAnalyzer1` and newer
- A program's own fallback fonts in a paragraph. NyuOS remembers them but does not use them yet.
- Color emoji in Direct2D
- Targets for WIC bitmaps and DXGI surfaces

## What comes next

Direct2D 1.1 draws to a DXGI surface. That needs these steps, in this order:

1. `dxgi.dll` with adapter, surface and swap chain, on the processor at first
2. a Direct3D 11 device that can create these surfaces
3. `ID2D1Factory1`, `ID2D1Device` and `ID2D1DeviceContext` with effects, command lists and bitmaps as targets

Browsers look for the same libraries. They must not find half a Direct3D 11, or they take a path that ends midway. It will therefore only arrive once it holds up. Until then there is only the small device without a graphics card that shows finished pictures, see [Windows programs](Windows-Programs.md).

Later, Direct2D reaches the graphics card through Direct3D 11, DXVK and Vulkan, see [Graphics card](Kernel-Graphics-Card.md). Outlines and paragraphs stay as they are. Only the filling moves to the card.
