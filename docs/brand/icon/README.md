# jaal app icon

The mark is a four-petal kolam: one unbroken line looping round four dots. It has two looks.

| Look | Tile | Line | Dots |
|---|---|---|---|
| Light (Clay) | `#f6eee3` | `#c4502a` | `#2a1d16` |
| Dark (Ink) | `#111114` | `#ffffff` | `#ff8a5c` |

`bun run icons` writes every file here from `scripts/make-icons.ts`. Change the script and run it again instead of editing the files by hand. It leaves this README alone.

## Files

| File | What it is |
|---|---|
| `jaal.ico` | Windows app icon, light (Clay), full-bleed tile. Holds 16, 24, 32, 48, 64 and 256 px, each stored as PNG |
| `jaal.icns` | macOS app icon, light (Clay), on Apple's icon grid. Holds 16, 32, 128, 256 and 512 pt at 1x and 2x (16 to 1024 px) |
| `svg/icon-light.svg`, `svg/icon-dark.svg` | macOS masters: 1024 canvas, 824 squircle tile, drop shadow |
| `svg/flat-light.svg`, `svg/flat-dark.svg` | Full-bleed masters for Windows, favicons and icons inside the app |
| `png/icon-{light,dark}-{16,32,64,128,256,512,1024}.png` | The macOS layout rendered at each size |
| `icon-composer/{light,dark}-{line,dots}.svg` | Layers for Apple's Icon Composer, on a transparent 1024 canvas |

Windows app icons don't change with the system theme, so `jaal.ico` is Clay only.

A classic `.icns` also has one look. macOS 26 switches an app icon between light and dark only when the icon is an Icon Composer `.icon` file, and Icon Composer comes with Xcode. To make one, import the `icon-composer` layers, set the light and dark appearances to the colors above, and save `jaal.icon`.

Below 24 px the dots drop out and the line gets heavier, so the smallest sizes don't turn into a blob.
