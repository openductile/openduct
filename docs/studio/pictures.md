# Pictures

One picture often has to suit several places, each with its own limits: a photo for a post is a JPEG under a number
of bytes for one network and a shape within a range for another; a shop wants a square thumbnail; a document wants
the place a photo was taken left out. The **Change a picture** step (`picture`) does that work on a picture of the
run - an upload, an HTTP answer, an attachment, a file another step made (see [files between steps](files.md)) - and
gives a new file, or the picture's details.

```yaml
- name: square
  picture:
    file: '{{ value.photo }}'
    actions:
      - crop: "1:1"
      - resize: { width: 1080 }
      - convert: jpeg
      - compress: 1 MB
```

Its actions are done in order, one after another, on the picture the one before made. Its settings:

| Setting | What it is |
|---|---|
| `file` | A formula giving the picture (`'{{ steps.download.body }}'`). Written alone - `picture: '{{ value.photo }}'` - the step gives the picture's details |
| `actions` | The list of actions below, at most 20. With none, or `info`, the picture's details |
| `name` | The new file's name, a template. By default the picture's own, its extension the new format's (`beach.webp` made a JPEG is `beach.jpg`) |
| `keep_metadata` | `true` keeps the picture's EXIF data. By default it is left out |

## Actions

| Action | What it does |
|---|---|
| `info` | The picture's details, alone: `width`, `height` (upright), `format`, `size`, `transparent` (a pixel that is not wholly opaque), `animated`, `metadata` (it holds EXIF, XMP or comments) and `location` (it says where it was taken) |
| `resize` | `{ width, height, fit, enlarge }`. `fit: within` (the default) keeps the shape, as large as fits the box (a width or a height alone is a box with that side); `fill` covers the box and cuts what is over, centred; `exact` stretches to it. A picture is never enlarged unless `enlarge: true` - within, it stays as it is; to fill, it is only cut to the box's shape; made exact, the step says so |
| `crop` | A shape - `"1:1"`, `"4:5"`, `1.91`, or a range, `"4:5 to 1.91:1"` - cut from the middle only as much as it takes to fit; or a box, `{ x, y, width, height }`, in pixels from the top left (cut at the picture's edge) |
| `pad` | `{ ratio, fill }`: the canvas made larger until the picture has the shape (or is within the range), the picture in its middle. `fill` is a colour - `white` (the default), `black`, `transparent`, `#rgb`, `#rrggbb`, `#rrggbbaa` - or `blur`, the picture itself enlarged and blurred behind |
| `rotate` | `90`, `180` or `270` degrees, clockwise (`-90` is `270`) |
| `convert` | `jpeg`, `png`, `webp` or `gif`; or `{ format, quality, background }`: a JPEG's `quality` (1 to 100; 90 by default), and the colour a transparent part becomes in a JPEG, which has none (`white` by default) |
| `overlay` | A logo: `{ picture, at, size, margin, opacity }`. `picture` is a formula giving it (a PNG keeps its transparency); `at` is `bottom_right` (the default), `bottom_left`, `top_right`, `top_left` or `center`; `size` its width, in pixels or as a share of the picture's (`"20%"`, the default); `margin` from the edges, in pixels or as a share of the shorter side (`"3%"`); `opacity` from 0 to 1 |
| `preset` | A platform's limits, from its own documentation: `instagram`, `bluesky`, `x`, `facebook` or `linkedin` (see [presets](#presets)) |
| `compress` | At most this many bytes: `1 MB`, `800 KB`, `2 MiB` or a number (KB and MB are thousands and millions, KiB and MiB 1,024s). Written as `{ under, min_quality, min_width }`: a JPEG is written again at the highest quality from its own (90) down to `min_quality` (60) that fits; if none does - or for PNG, WebP and GIF, which lose nothing - it is made narrower, step by step, down to `min_width` pixels (320). When even that does not fit, the step stops and says what it came to. It comes once, last |
| `strip_metadata` | Only the picture's metadata left out - what every other action does too |

Each action is a record with one key (`- resize: { width: 300 }`), or its name alone for `info` and
`strip_metadata`. The result is the new file - `file`, `name`, `type`, `size` - with its `width`, `height`,
`format`, `quality` (a JPEG written again), `metadata` and `location` (what it still holds), and `original`, the
picture it was made from (`width`, `height`, `format`, `size`). Send it, attach it, keep it or change it again.

## Examples

A photo for three networks - each its own step, each a file of its own:

```yaml
- name: instagram          # a JPEG within 4:5 to 1.91:1, at most 1440 wide, under 8 MB
  picture: { file: '{{ value.photo }}', actions: [{ preset: instagram }] }
- name: bluesky            # under 2,000,000 bytes, and a square with the photo blurred behind it
  picture:
    file: '{{ value.photo }}'
    actions: [{ pad: { ratio: "1:1", fill: blur } }, { convert: jpeg }, { preset: bluesky }]
- name: linkedin           # a JPEG, PNG or GIF of fewer than 36,152,320 pixels, with the logo
  picture:
    file: '{{ value.photo }}'
    actions:
      - overlay: { picture: '{{ steps.logo.body }}', at: bottom_right, size: 15% }
      - preset: linkedin
```

A thumbnail for a catalogue, named after the product:

```yaml
- name: thumbnail
  picture:
    file: '{{ steps.download.body }}'
    name: '{{ "thumb-" & value.sku & ".webp" }}'
    actions: [{ resize: { width: 300, height: 300, fit: fill } }, { convert: webp }]
```

A photo sent on without where it was taken - and a check, first, of whether it says:

```yaml
- name: about
  picture: '{{ value.photo }}'                                  # steps.about.location
- name: clean
  picture: { file: '{{ value.photo }}', actions: [strip_metadata] }
```

## Presets

A preset is a platform's limits for a picture sent through its API, as its own documentation states them - those,
and nothing guessed. A platform that states none has no preset. "MB" is read as a million bytes, the smaller of its
two readings, so a picture made under it is under the limit either way. Read on 2026-12-13:

| Preset | Its actions | The documentation's words |
|---|---|---|
| `instagram` | crop to `4:5 to 1.91:1`, resize within 1440 wide, convert to JPEG, compress under 8,000,000 bytes (no narrower than 320) | [Instagram Graph API, IG User Media](https://developers.facebook.com/docs/instagram-platform/instagram-graph-api/reference/ig-user/media), *Image Specifications*: "Format: JPEG", "File size: 8 MB maximum.", "Aspect ratio: Must be within a 4:5 to 1.91:1 range", "Minimum width: 320 (will be scaled up to the minimum if necessary)", "Maximum width: 1440 (will be scaled down to the maximum if necessary)". The page gives no date |
| `bluesky` | compress under 2,000,000 bytes | [the `app.bsky.embed.images` lexicon](https://github.com/bluesky-social/atproto/blob/main/packages/api/lexicons/app/bsky/embed/images.json): `"maxSize": 2000000`, "The raw image file. May be up to 2 MB, formerly limited to 1 MB.", `"accept": ["image/*"]`, at most 4 pictures a post. Raised from 1 MB on 2026-04-08 |
| `x` | compress under 5,000,000 bytes | [X API, media best practices](https://docs.x.com/x-api/media/quickstart/best-practices): "Image size: <= 5 MB", "Supported image media types: JPG, PNG, GIF, WEBP". The page gives no date |
| `facebook` | a WebP made a JPEG (JPEG, PNG and GIF kept), compress under 10,000,000 bytes | [Graph API, Page Photos](https://developers.facebook.com/docs/graph-api/reference/page/photos/): ".jpeg, .bmp, .png, .gif, .tiff", "Files can not exceed 10MB." The page gives no date |
| `linkedin` | a WebP made a JPEG (JPEG, PNG and GIF kept), made smaller to fewer than 36,152,320 pixels | [LinkedIn Images API](https://learn.microsoft.com/en-us/linkedin/marketing/community-management/shares/images-api): "Images with less than 36,152,320 pixels.", "JPG, GIF, and PNG formats". The page updated 2026-06-24 |

A preset is a list of actions like any other: actions after it are done after it, and one before it is done first
(a `pad` before `preset: instagram`, to keep the whole photo instead of cropping it). Its compress, if it has one, is
the step's last action.

## What it reads and writes

- **Formats:** JPEG, PNG, WebP and GIF are read and written. WebP is written lossless - the same pixels, often
  larger than a JPEG; convert to JPEG to make a photo small. HEIC, HEIF and AVIF (what many phones take), TIFF, BMP
  and SVG are not read: the step says which it was given. An animated GIF, PNG or WebP keeps its first picture when
  it is changed; only its metadata left out, it still moves.
- **Upright:** a photo the camera held sideways is turned the way its EXIF data says, before anything else - in its
  details too.
- **Metadata:** EXIF data (the place, the time, the camera, often the owner's name), XMP and comments are left out by
  default. A picture whose pixels and format do not change is not written again: the same bytes, without those
  parts (unless it must be turned upright, which only writing it again does). `keep_metadata: true` keeps its EXIF data - turned upright, so it no longer says to turn it - where the
  format holds it (a GIF does not); XMP and comments are not carried into a picture written again. The colour
  profile is always kept: it is how the colours look, not who took them.
- **Colours:** 8 bits a channel; a picture with more is written with 8.

## Limits

- At most 50,000,000 pixels and 20,000 pixels a side, read from the picture's header and refused before anything is
  decoded - a small file that claims to be a huge picture is refused at once. A size an action would make is held
  to the same limits. At most 256 MiB to decode one picture.
- A file is at most 10 MiB, as every file of a run; a picture made larger than that says so - compress it.
- A minute for a step's work, its wait included. The picture steps of one OpenDuct share room for 64 million pixels
  at a time; a step waits for room rather than going over it.
- A damaged picture, or one cut short, is refused, saying so. The pictures are read and written by OpenDuct's own
  code and pure-Rust libraries - no program is run, and nothing is sent anywhere.
