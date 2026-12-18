# /// script
# requires-python = ">=3.10"
# dependencies = ["pillow>=10"]
# ///
"""Build one offline report from reviewed screenshots and a JSON manifest."""

import argparse
import base64
import json
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter, ImageOps


def text(row, key):
    value = row[key]
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"Expected non-empty text for {key}")
    return value.strip()


def read_image(root, name):
    path = (root / name).resolve()
    if not path.is_relative_to(root) or Path(name).is_absolute():
        raise ValueError(f"Use a relative image path inside {root}")
    with Image.open(path) as source:
        image = ImageOps.exif_transpose(source).convert("RGB")
        image.info.clear()
        return image


def embed(image):
    data = BytesIO()
    image.save(data, "PNG")
    return "data:image/png;base64," + base64.b64encode(data.getvalue()).decode()


def compare(design, actual):
    if design.size != actual.size:
        raise ValueError(f"Recapture at matching sizes: {design.size} vs {actual.size}")
    # Keep the blur and threshold aligned with ui-review's compare.py.
    blur = ImageFilter.GaussianBlur(1)
    diff = ImageChops.difference(design.filter(blur), actual.filter(blur))
    mask = diff.convert("L").point(lambda v: 255 if v > 24 else 0)
    heat = Image.composite(Image.new("RGB", mask.size, "#ff0050"),
                           ImageOps.grayscale(actual).convert("RGB"), mask)
    percent = 100 * mask.histogram()[255] / (mask.width * mask.height)
    return dict(heat=embed(heat), percent=round(percent, 2))


def collect(source):
    root = source.parent
    raw = json.loads(source.read_text(encoding="utf-8"))
    report = {k: text(raw, k) for k in ("title", "summary", "build", "scope", "lang")}
    if report["lang"] not in ("vi", "en"):
        raise ValueError("Choose vi or en")
    checks, steps, findings, pairs = [], [], [], []
    for row in raw["checks"]:
        check = {k: text(row, k) for k in ("label", "status", "proof")}
        if check["status"] not in ("pass", "fail", "blocked", "skipped"):
            raise ValueError(f"Unknown status for {check['label']}")
        checks.append(check)
    if not checks:
        raise ValueError("Include a check, even if blocked or skipped")
    for row in raw["steps"]:
        shot = read_image(root, text(row, "image"))
        steps.append(dict(label=text(row, "label"), note=text(row, "note"),
                          time=text(row, "time") if "time" in row else "", image=embed(shot)))
    for row in raw.get("findings", []):
        refs = row.get("steps", [])
        if any(type(i) is not int or not 1 <= i <= len(steps) for i in refs):
            raise ValueError(f"Unknown step in {row['title']}")
        findings.append(dict(title=text(row, "title"), detail=text(row, "detail"), steps=refs))
    for row in raw.get("pairs", []):
        design = read_image(root, text(row, "design"))
        actual = read_image(root, text(row, "actual"))
        pairs.append(dict(label=text(row, "label"), note=text(row, "note"),
                          size=f"{actual.width} × {actual.height}",
                          design=embed(design), actual=embed(actual), **compare(design, actual)))
    return dict(**report, checks=checks, steps=steps, findings=findings, pairs=pairs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.suffix.lower() != ".html" or args.output.resolve() == args.manifest.resolve():
        parser.error("Use a separate .html output file")
    try:
        report = collect(args.manifest.resolve())
        template = Path(__file__).resolve().parents[1] / "assets" / "report.html"
        data = json.dumps(report, ensure_ascii=False).replace("<", r"\u003c")
        html = template.read_text(encoding="utf-8").replace("__REPORT__", data)
        args.output.write_text(html, encoding="utf-8")
    except (KeyError, ValueError, TypeError, OSError) as error:
        parser.error(str(error))
    print(args.output.resolve())


if __name__ == "__main__":
    main()
