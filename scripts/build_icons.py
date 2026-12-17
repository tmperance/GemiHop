import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter


def tight_crop(im: Image.Image) -> Image.Image:
    w, h = im.size
    px = im.load()
    min_x, min_y = w, h
    max_x, max_y = -1, -1
    for y in range(h):
        for x in range(w):
            if px[x, y][3] >= 24:
                if x < min_x:
                    min_x = x
                if x > max_x:
                    max_x = x
                if y < min_y:
                    min_y = y
                if y > max_y:
                    max_y = y
    if max_x <= min_x or max_y <= min_y:
        return im
    return im.crop((min_x, min_y, max_x + 1, max_y + 1))


def clean_and_center_rgba(src: Image.Image, target_size: int = 512) -> Image.Image:
    rgba = src.convert("RGBA")
    w, h = rgba.size
    px = rgba.load()

    # Remove faint near-zero alpha noise without altering valid anti-aliased edges
    for y in range(h):
        for x in range(w):
            if px[x, y][3] < 8:
                px[x, y] = (0, 0, 0, 0)

    cropped = tight_crop(rgba)
    # Option D: clockwise -15 deg tilt with 0% padding so diagonal fills tray slot
    tilted = tight_crop(cropped.rotate(-15, resample=Image.Resampling.BICUBIC, expand=True))

    cw, ch = tilted.size
    side = max(cw, ch)
    square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    ox = (side - cw) // 2
    oy = (side - ch) // 2
    square.alpha_composite(tilted, (ox, oy))

    return square.resize((target_size, target_size), Image.Resampling.LANCZOS)


def to_premultiplied_bgra(img: Image.Image) -> bytes:
    rgba = img.convert("RGBA")
    out = bytearray(rgba.width * rgba.height * 4)
    i = 0
    for r, g, b, a in rgba.getdata():
        if a == 0:
            out[i : i + 4] = b"\x00\x00\x00\x00"
        elif a == 255:
            out[i] = b
            out[i + 1] = g
            out[i + 2] = r
            out[i + 3] = 255
        else:
            out[i] = (b * a + 127) // 255
            out[i + 1] = (g * a + 127) // 255
            out[i + 2] = (r * a + 127) // 255
            out[i + 3] = a
        i += 4
    return bytes(out)


def main() -> None:
    if len(sys.argv) < 2:
        raise SystemExit("Usage: build_icons.py <source_png> [preview_png]")

    src_path = Path(sys.argv[1])
    project_root = Path(__file__).resolve().parent.parent
    assets_dir = project_root / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)

    src_img = Image.open(src_path)
    icon_source = assets_dir / "icon_source.png"
    if src_path.resolve() != icon_source.resolve():
        src_img.save(icon_source, format="PNG")
    base = clean_and_center_rgba(src_img, 512)

    # Save multi-resolution Windows ICO (straight RGBA)
    ico_base = base.resize((256, 256), Image.Resampling.LANCZOS)
    ico_base.save(
        assets_dir / "app.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (256, 256)],
    )

    rendered = {}
    for sz in (16, 24, 32, 48):
        img = base.resize((sz, sz), Image.Resampling.LANCZOS)
        r, g, b, a = img.split()
        rgb = Image.merge("RGB", (r, g, b)).filter(
            ImageFilter.UnsharpMask(radius=0.8, percent=55, threshold=2)
        )
        r2, g2, b2 = rgb.split()
        sharpened = Image.merge("RGBA", (r2, g2, b2, a))
        rendered[sz] = sharpened
        (assets_dir / f"tray_{sz}.bgra").write_bytes(to_premultiplied_bgra(sharpened))

    if len(sys.argv) >= 3:
        preview_path = Path(sys.argv[2])
        preview_path.parent.mkdir(parents=True, exist_ok=True)
        prev = Image.new("RGBA", (520, 260), (32, 32, 36, 255))
        draw = ImageDraw.Draw(prev)
        draw.rectangle((0, 145, 520, 260), fill=(243, 243, 243, 255))
        sizes_to_show = [
            (128, base.resize((128, 128), Image.Resampling.LANCZOS)),
            (48, rendered[48]),
            (32, rendered[32]),
            (24, rendered[24]),
            (16, rendered[16]),
        ]
        x = 20
        for sz, im in sizes_to_show:
            y_dark = 72 - sz // 2
            prev.alpha_composite(im, (x, y_dark))
            if sz <= 48:
                y_light = 202 - sz // 2
                prev.alpha_composite(im, (x, y_light))
            else:
                small_96 = base.resize((96, 96), Image.Resampling.LANCZOS)
                prev.alpha_composite(small_96, (x + 16, 154))
            x += sz + 28
        prev.save(preview_path)

    print("Rebuilt app.ico and tray_{16,24,32,48}.bgra from user note PNG.")


if __name__ == "__main__":
    main()
