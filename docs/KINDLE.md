# Send to Kindle: Volume-Based Manga EPUB Publisher

Horust can package downloaded chapters into Kindle-friendly EPUB 3 volumes. The feature lives in the **Send to Kindle** tab and in `src/kindle/`. Source files are read only; conversion writes only to the folder you choose.

## Export modes

- **Volumes** groups selected chapters into volumes and writes one EPUB per volume.
- **One book per selection** combines all selected chapters into one EPUB.
- **One book per chapter** writes one EPUB per selected chapter.

Volume mode never invents official boundaries. When explicit metadata is missing, unassigned chapters stay visible in the manual editor until you assign them or apply your own grouping rule.

## Volume detection and grouping

Grouping checks, in order:

1. Source `ComicInfo.xml` `<Volume>` metadata.
2. Existing chapter or series metadata, including explicit `Volume N` / `Vol. N` labels in chapter names or paths.
3. Manual assignments and chapter reordering in the editor.
4. A user-configured grouping rule (chapters per volume) for remaining unassigned chapters.

The editor lets you create, rename, and remove empty volumes; move chapters between volumes; reorder chapters within a volume; choose covers; and review the final grouping before conversion. Grouping logic is isolated in `src/kindle/volume.rs` and does not depend on EPUB rendering.

## Volume layout and metadata

Each volume can include:

- Front cover and optional back cover.
- Configurable title page with series title, volume label/number, and author when available.
- EPUB navigation document (table of contents) with chapter entries; optionally shown as a contents page.
- Optional chapter title pages.
- Manga pages in strict reading order.

The OPF declares title, language, identifier, author/description when present, series collection and volume position, fixed-layout metadata, reading direction, and cover metadata. Every XHTML page references exactly one local image. Layout and metadata are configurable from the export screen.

## Covers

Supported cover sources are:

- Series cover file (`cover.*`) when present.
- Local image chosen by the user.
- An in-memory provided image through the library API (`Cover::Provided`).
- A clean generated text cover using the series title and volume label when no image is available.
- No cover, if selected explicitly.

Covers preserve their aspect ratio inside the selected Kindle viewport. The UI can preview the rendered cover before conversion. Generated text covers are labeled **Generated text cover**; they are fallbacks, not official artwork. EPUB files declare the cover with the EPUB 3 `cover-image` manifest property and legacy `<meta name="cover">` metadata for Kindle tools.

## EPUB generation and validation

`src/kindle/epub.rs` writes EPUB 3 fixed-layout packages with a stored `mimetype` first, `META-INF/container.xml`, OPF package metadata, navigation document, stylesheet, covers, and XHTML image pages. `src/kindle/validate.rs` parses the complete archive before a file is considered successful: it checks ZIP paths, MIME type, container/OPF structure, required metadata, manifest and spine references, reading direction, page order, cover declaration/metadata, internal image/navigation links, and image formats.

Generated files are written to a temporary directory, validated, and only then published to the output folder. Duplicate filenames are avoided with a numeric suffix.

## File naming

Predictable names are produced by `kindle::filename`:

- `Example_Manga_Volume_001.epub`
- `Example_Manga_Volume_001_Part_01.epub`
- `Example_Manga_Chapter_001.epub` (one book per chapter)

Unsafe path characters are replaced, reserved Windows device names are prefixed, and existing files are never overwritten.

## Size checks and splitting

After each EPUB is generated, Horust measures the actual file:

- **Web upload** checks the exact EPUB against the 200,000,000-byte web limit.
- **Gmail** builds the actual MIME message with base64 attachment and headers and checks the complete message against the 25,000,000-byte Gmail limit (with a 50,000,000-byte raw guard).

When a volume exceeds the delivery limit, it is split recursively in reading order. Splits prefer chapter boundaries; if a single chapter is too large, its pages are split without omissions. Parts keep the original volume number and use sequential names such as `Example_Manga_Volume_001_Part_01.epub` and `Example_Manga_Volume_001_Part_02.epub`. The conversion summary reports each part, file size, page count, cover source, and validation result.

## UI workflow

1. Open **Send to Kindle** (or **Send to Kindle** from a series).
2. Choose a series and chapters; select an export mode.
3. Configure volume grouping, metadata (series title, author, description, language), Kindle model, reading direction, image scaling, JPEG quality, optional layout pages, covers, route, and output folder.
4. Review the grouping and preview covers.
5. Convert and review the validated output files. For Gmail, confirm the recipient before sending.

The selected Kindle model is saved as the default preference immediately. Output folder, addresses, and other conversion inputs are kept for the session (output and addresses are saved on export). The first conversion requires choosing a Kindle model; KCC is optional and only preprocesses isolated page copies, never publishing its intermediate EPUB.

## Tests

- `tests/kindle.rs` covers metadata precedence/manual editing, duplicate/empty validation, safe names, invalid covers/images, missing covers, real EPUB validation and escaping, delivery size/MIME limits.
- `src/kindle/publish.rs` unit tests cover oversized volume splitting at chapter boundaries and page-preserving chapter splits.
- `src/ui/tests.rs` includes an end-to-end UI export that validates the resulting EPUB.

Limitations: EPUB import/reading is not part of this feature, and KCC must be installed separately if selected.
