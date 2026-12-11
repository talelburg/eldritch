# Card backs

`back_player.webp` and `back_encounter.webp` are the two generic card backs (`GLOSSARY.md`, UI vocabulary, **Card back**): the player back every face-down player card shows, and the encounter back every face-down encounter card shows. `src/card_image.rs`'s `CardBack` renders a face-down card, and `style.css` draws the image as its background. Trunk copies both files into `dist/` beside the stylesheet (`index.html`, `rel="copy-file"`).

## Source

Downloaded once on 2026-12-11, with `curl`, from arkhamhorror.app's asset host:

| File | Source URL | Source size | Source SHA-256 |
|---|---|---|---|
| `back_player.webp` | `https://assets.arkhamhorror.app/img/arkham/backs/back_player.jpg` | 1619 × 2321 JPEG, 1,564,937 bytes | `05c411a181b17b24184fcc532c03b4871f578f52f67870ed0fc6170e09006010` |
| `back_encounter.webp` | `https://assets.arkhamhorror.app/img/arkham/backs/back_encounter.jpg` | 1642 × 2338 JPEG, 1,738,987 bytes | `02d2874adab50c46fa06e8d5848d3e4193ce25a4e76bde1a9e112bf75d77d2c4` |

Nothing loads from arkhamhorror.app at runtime.

## Conversion

Pillow 13.0.0 (Python 3, in a throwaway venv outside the repo), the same steps for each file:

1. Open the JPEG and convert it to RGB.
2. Resize to 600 px tall, the width scaled to keep the aspect ratio (rounded), with `Image.Resampling.LANCZOS`.
3. Save as WebP with `quality=80, method=6`. No EXIF or other metadata is carried over.

```python
with Image.open(src) as im:
    im = im.convert("RGB")
    width = round(im.width * 600 / im.height)
    im.resize((width, 600), Image.Resampling.LANCZOS).save(dst, "WEBP", quality=80, method=6)
```

| File | Size | Bytes | SHA-256 |
|---|---|---|---|
| `back_player.webp` | 419 × 600 | 54,256 | `86157cb2a72c1fdb47a702e612cdcf73c3f8fbeee5bae38b2027c9ae92e39c7e` |
| `back_encounter.webp` | 421 × 600 | 46,624 | `8cad0153a1335f1e4ab799b7053ca566bbad9ba90309edba25ed3757810b88c3` |

## Licence

The backs are Fantasy Flight Games' art, all rights reserved. Bundling them is a deliberate exception to "Never re-host card art", recorded with its reasons in [`docs/product-decisions.md`](../../../../docs/product-decisions.md) → Legal posture.
