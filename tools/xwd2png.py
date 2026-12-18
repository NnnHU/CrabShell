#!/usr/bin/env python3
"""Turn an X11 window dump (`xwd`) into a PNG.

Usage: xwd2png.py dump.xwd out.png
       xwd2png.py dump.xwd out.png --rect X Y W H
       xwd2png.py dump.xwd out.png --around X Y W H [--color RRGGBB]

Without either option the whole dump is converted. `--rect` crops to exactly that
rectangle, as `xwininfo` reports the window. `--around` crops to the bounding box
of the window's background `--color` (default CrabShell's) inside the rectangle
widened by a margin, which finds the real edges even when the window manager
places the window a few pixels off what it reports.
"""

import argparse
import struct
import sys

from PIL import Image, ImageChops

MARGIN = 48


def load_xwd(path):
    with open(path, "rb") as file:
        data = file.read()

    # The header is 25 big-endian 32-bit words, then the window name, then the colormap.
    words = struct.unpack(">25I", data[:100])
    header_size, _, _, _, width, height, _, byte_order, _, _, _, bits_per_pixel, bytes_per_line = words[:13]
    ncolors = words[19]
    offset = header_size + 12 * ncolors

    # TrueColor dumps come as 3 or 4 bytes per pixel, least significant byte first on x86.
    mode = {(32, 0): "BGRX", (32, 1): "XRGB", (24, 0): "BGR", (24, 1): "RGB"}.get((bits_per_pixel, byte_order))
    if mode is None:
        sys.exit(f"unsupported pixel format: {bits_per_pixel} bits, byte order {byte_order}")
    return Image.frombytes("RGB", (width, height), data[offset : offset + bytes_per_line * height], "raw", mode, bytes_per_line)


def mask_of(image, color):
    """A mask of the pixels that have exactly `color`."""
    wanted = tuple(int(color[i : i + 2], 16) for i in (0, 2, 4))
    channels = image.split()
    masks = [channel.point(lambda value, want=want: 255 if value == want else 0) for channel, want in zip(channels, wanted)]
    return ImageChops.multiply(ImageChops.multiply(masks[0], masks[1]), masks[2])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("dump")
    parser.add_argument("out")
    parser.add_argument("--rect", nargs=4, type=int, metavar=("X", "Y", "W", "H"))
    parser.add_argument("--around", nargs=4, type=int, metavar=("X", "Y", "W", "H"))
    parser.add_argument("--color", default="282c34", help="the window's background, as RRGGBB")
    args = parser.parse_args()

    image = load_xwd(args.dump)
    if args.rect:
        x, y, width, height = args.rect
        image = image.crop((max(0, x), max(0, y), min(image.width, x + width), min(image.height, y + height)))
    elif args.around:
        x, y, width, height = args.around
        around = (max(0, x - MARGIN), max(0, y - MARGIN), min(image.width, x + width + MARGIN), min(image.height, y + height + MARGIN))
        box = mask_of(image.crop(around), args.color).getbbox()
        if box is None:
            sys.exit(f"no pixel has the color {args.color} around the window")
        image = image.crop((around[0] + box[0], around[1] + box[1], around[0] + box[2], around[1] + box[3]))
    image.save(args.out)


if __name__ == "__main__":
    main()
