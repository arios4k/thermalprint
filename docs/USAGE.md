# Using ThermalPrint

[Back to the project](../README.md)

## First label: a downloaded PDF

1. Download your shipping label PDF from its carrier or marketplace. If you print on the default 4 × 6 in label, choose the 4 × 6 label size when you buy or download it and save it as a PDF (for example, the 4 × 6 label size in USPS Click-N-Ship; UPS, FedEx, Pirate Ship, eBay, Etsy, and most other services offer the same option).
2. Open ThermalPrint and choose **Add labels**, or drag the PDF into the window.
3. Inspect the automatic crop in **Original / crop**. If instructions or several content groups are present, select the appropriate region. Use **Manual** to draw, move, or resize a crop when needed.
4. Check the preview for every address, tracking number, carrier mark, and barcode quiet zone. Confirm **I checked the crop and barcode edges** when the app asks you to review a crop.
5. Select **4 × 6 in**, your printer, and the matching media advertised by its driver. Choose **Print label**. Alternatively, export a PDF or PNG for inspection.

For a correctly sized 4 × 6 source, the automatic proposal may be the whole page. You can always switch to Full page.

## 📦 Printing several labels

Choose several files in **Add labels**, or drop several files together. Each PDF page is added as a queue entry. ZPL label files (`.zpl`, or `.prn` and `.txt` files that hold ZPL) open the same way: each label in the file is drawn at its own size and resolution, with real barcodes (Code 128, Code 39, Code 93, Interleaved 2 of 5, EAN, UPC, Codabar, QR, Data Matrix, PDF417, Aztec, and MaxiCode), and becomes its own queue entry. A file that uses a barcode type ThermalPrint cannot draw yet, or stored formats (`^DF`/`^XF`), is refused with a message rather than printed wrong. When Automatic mode finds multiple separated regions on one page, **Queue all detected regions** replaces that page's current queue entry with one entry per proposed region.

Select each entry in the queue to inspect and adjust it. Crops, extraction mode, and review state are remembered per queue entry. Use **Move up**, **Move down**, and **Remove** to arrange the print order. **Print all** requires every entry to be reviewed and submits the jobs to CUPS **one after another in queue order**. Unless **Keep going if a label fails** is ticked, the batch stops at the first load, layout, or CUPS error and reports how many jobs were submitted; with that option on, failed labels are skipped, stay in the queue, and are listed in the message. **Skip review for automatic crops** treats labels added afterwards as reviewed, so use it only for layouts you trust. A thumbnail strip, **Alt+Left** / **Alt+Right**, and a second row above the preview (previous/next, **Reviewed**, and a green **Print** button) make it quicker to move through and print the queue; **Ctrl+Enter** prints the current label and shows the next one. Submission order is not a guarantee of physical print completion; use **Job status** and the printer itself to check progress.

Paper size, DPI, rotation, margins, scaling, enhancement, printer, media, resolution, and copies are shared settings for the batch. The app re-renders each queued page at print resolution when submitting it. A label that would clip is blocked rather than silently cut off.

## 🎨 Design a label from scratch

With **Print labels automatically** (off by default, under *Watch a folder*), single-page labels whose crop needs no review print by themselves a few seconds after they land in the watch folder, one copy each even when **Copies** is set higher, with a Cancel button, a Pause button, a per-minute limit and an optional file-name filter. Use a folder that only receives labels. Labels saved in the watch folder while ThermalPrint is closed are added to the queue when it opens (it remembers when it last checked the folder) and, with automatic printing on, print like any new label after the countdown. See the manual page on folder watching.

A QR code can carry a logo in its center (**Logo in the center** in the properties panel). The code then uses the highest error correction and at least 37 × 37 squares, and the logo box is limited to 30 % of the code's width; tests decode rendered codes to check that this still scans. Scan one printed label before a large batch.

Open **Label Designer** and choose a blank canvas or one of the built-in templates. Set width and height in millimeters, or tick **Round label (die cut)** and set the **Diameter** for round stickers, then add text, a proper Code 128/Code 39/EAN-13/UPC-A barcode, a QR code, a shape, or an image. Click an object to edit its content and exact geometry in the properties inspector. Drag it on the canvas or drag its resize handle; Shift-click selects several objects. The toolbar provides undo/redo, zoom, grid/snap controls, save/open, export, and printing. How many copies **Print** sends is set by the **Copies** box beside it in the toolbar, or on the Label tab (1 to start); labels printed automatically always print one copy. Designs are saved as `.thermalprint` files with a versioned JSON schema and embedded image data.

The editor renders output at the selected printer DPI in a background worker. Save/print/export jobs run separately from the canvas. Design PDF and PNG export use the full-resolution output, while SVG export wraps that raster output in an SVG container. ZPL export uses `^GFA` raster data at the selected DPI; direct ZPL printing requires a CUPS raw queue configured for a ZPL-compatible printer. Selecting a regular PDF queue for raw ZPL will not work. The app does not create or certify postage, carrier service marks, or tracking numbers.

### Fonts

The font button of a text object opens **Choose a font**, a window with a search box and three groups: **Built in** (the default DejaVu Sans plus Condensed, Monospace, Serif, Headline and Rounded, which come with ThermalPrint and print the same on every computer), **Your fonts** (`.ttf` or `.otf` files you add, copied into ThermalPrint's `fonts` folder), and **On this computer** (the system's installed fonts, found through fontconfig, with a search box). A design stores only the font name, so your own and the computer's fonts must be installed on any other computer that prints it; otherwise the default font is used. Bold uses the font's bold face when it has one. New text starts with the font you chose last (remembered between sessions), or the default font until you choose one, and the font window opens at the text's current font.

### Curved text

Tick **Curve text along an arc** on a text object to set its letters on a circle, as around the rim of a round label. **Radius** is the distance from the centre of the text box to the letter baseline, and **From** and **To** are the ends of the arc in degrees clockwise from twelve o'clock. The text is centred between the two angles and shrinks when the word is longer than the arc, so letters never overlap or run past the ends; the box grows around its centre to hold the whole arc. Running the arc the other way, for example 242° to 118°, makes lettering along the bottom read normally. Alignment, wrapping, shrink-to-fit, and italic do not apply while the curve is on, and each line of a multi-line text runs on its own circle. Curved text prints, exports, and lays out on sheets like any other text.

### Rotated printing

Some labels are read sideways: wide content across the long side of a 4 × 6 label. In **Label setup**, tick **Rotate 90° when printing** to design the label on its side so the text reads straight; it is rotated 90° when it prints, so it fits the label stock as loaded. It is optional and off by default. A banner over the canvas says the label is rotated when it prints, an **As printed** card shows it the way it comes out of the printer, and **Rotate the other way** changes the direction. Printing, numbered runs, spreadsheet batches, sheets and ZPL are rotated, and the media check, unprintable border and alignment offset use the printed label; PDF, PNG and SVG exports keep the design as drawn. Auto-length is not available with rotated printing. The setting is saved in the `.thermalprint` file.

### Built-in templates

Blank 4 × 6, shipping, return address, product barcode, inventory, QR code, asset tracking, shelf, price tag, name, and fragile layouts are included, along with a round 2 in sticker and a round rim text layout with curved lettering. Template text and code values are examples: replace them with your own data before printing. Saved `.thermalprint` designs can be reopened and reused.

### Label stock, spreadsheets, and serial numbers

On the **Label** tab, **Find by product number…** sets the label size from the number on the box: DYMO LabelWriter rolls (US and European numbers), Brother DK rolls, common direct thermal sizes, and Avery Letter and A4 sheets. Narrow address and file folder rolls turn on rotated printing, continuous rolls turn on auto-length, and an Avery sheet makes **Print on a sheet…** open with that sheet's paper, columns, rows, margins, and its separate gaps between columns and rows.

**File → Batch print from a spreadsheet…** reads Excel (`.xlsx`, `.xlsm`, `.xlsb`, `.xls`) and LibreOffice (`.ods`) workbooks directly, as well as CSV files, with a **Sheet** list for workbooks with several visible sheets. Whole numbers print without `.0`, dates print as `2026-12-31`, and formulas print their last calculated value. Workbooks can be up to 20 MB; the 500-row and 64-column limits are the same as for CSV.

With **Continue numbering after each print** ticked on the Label tab (the default), a print, number range, batch, or sheet that uses `${serial}` moves the serial number past the last one printed. A design saved to a file with no other unsaved changes is saved again by itself, so the next run picks up where this one stopped.

## 🔍 Extraction and layout

```mermaid
flowchart LR
    A[Local PDF or image] --> B[Render or decode page]
    B --> C[Propose crop]
    C --> D[Review or adjust crop]
    D --> E[Rotate and fit to paper]
    E --> F[Full-resolution output]
    F --> G[Preview]
    F --> H[PDF or PNG export]
    F --> I[CUPS print job]
```

### Automatic

Automatic mode identifies non-white content and proposes an outer crop with a safety buffer. It also looks for horizontal or vertical whitespace gaps that separate content groups. When a label-shaped region clearly dominates a separate instruction block, the proposed crop includes only the label, so those instructions are absent from the **processed preview**, export, and print. The original view still shows the entire document. If several regions are similarly plausible, Automatic keeps the full page until you select a candidate. A cropped proposal with excluded content requires your review before printing. This is layout analysis, not a carrier-specific label recognizer or proof that every carrier instruction was identified.

### Manual

Switch to **Original / crop**. Drag on the page to draw a crop, drag inside it to move it, or drag a corner to resize it. The green boundary describes the crop on the **original**, before rotation. The source document is never modified. Confirm the crop after checking its edges.

A crooked label can be straightened first. Automatic levels a page whose label sits crooked, and, when the label size is smaller than the page, prefers the region shaped like the label and turns a sideways label a quarter so it fills the paper. In Manual, **Straighten automatically** levels the page and puts the crop box around the label; the slider and **−**/**+** fine-tune the angle a tenth of a degree at a time, **Turn 90°** turns the page a quarter counterclockwise, and **Undo turns** shows it as it was. With a turn, the green boundary describes the crop on the straightened page. **Keep the label's shape** (on by default) keeps the crop box the shape of the label size, such as 4 × 6 in, while you draw or resize it.

### Full page

Fits the complete page to the selected paper. This is useful when the source is already a label, when boundaries are ambiguous, or when you need to preserve everything on the page.

### Fit, actual size, and custom scale

- **Fit within paper** preserves aspect ratio and scales the selected crop to the usable area inside the margins.
- **Actual size** uses the source's physical size. For raster images without a reliable physical size, ThermalPrint currently assumes 300 DPI.
- **Custom scale** applies the chosen percentage to that physical size.

The app warns when content is reduced substantially or source pixels are enlarged. If an actual-size or custom-scale layout exceeds the available area, output is marked clipped and printing/export is blocked until you adjust it. Source PDF pages are rasterized at 300 DPI, independently of the preview texture.

### Barcode care

ThermalPrint keeps proportions, centers content, and adds a crop buffer to help protect barcode quiet zones. Enhancement is **off by default**; its black-and-white threshold can harm thin bars. Inspect the original and processed preview, and print a test label. A successful PDF export or CUPS submission does **not** prove that a physical barcode will scan. ThermalPrint currently does not decode or validate barcodes, and enlarging low-quality pixels cannot restore lost detail.

## 🖨️ CUPS and printer setup

On Linux and macOS, ThermalPrint uses the CUPS client programs rather than brand-specific printer commands. It queries printer queues with `lpstat` and supported options with `lpoptions -l`. The selected output is sent through `lp` as a one-page PDF, with CUPS scaling disabled and the selected media and copy count supplied as job options.

1. Add your printer in your desktop's printer settings or CUPS administration interface.
2. Confirm the queue advertises the paper you loaded (for example, a 4 × 6 media choice). Select **Custom** only if the driver advertises it; ThermalPrint sends the exact output dimensions in millimeters.
3. Choose an advertised resolution if available, or leave the driver's default.
4. Print a test label and check the printer's physical margins, orientation, contrast, and feed behavior.

Print Center shows descriptive driver media names and a readiness summary. If the output size differs from the selected stock, **Match output to printer media** sets the output dimensions to that stock. In Label Designer, **Match label to printer media** resizes the canvas while preserving object sizes and positions; Undo can reverse it. If the smaller label size is intentional, choose matching printer media instead.

Printing terms such as CUPS and DPI have contextual help. **☰ → Printing terms** opens the searchable glossary. The interface, messages, glossary, and templates follow your system language: English, Spanish, German, French, Portuguese (Brazil), Italian, or Indonesian.

The printer panel gives a **best-effort hint** when a queue name or advertised media suggests a label printer. CUPS does not expose a definitive “thermal printer” flag, and a hint does not establish driver compatibility. Printer names and media choices come from your local CUPS configuration. Zebra, Rollo, Brother, ORGSTA, and other printers can work when their CUPS driver or driverless queue accepts the chosen media and PDF jobs. The ORGSTA hint is based on the queue name, not a driver guarantee. Raw ZPL is available only through a compatible CUPS raw queue.

**Job status** reports CUPS printer and pending-job information. A successful `lp` result means the scheduler accepted the job; it does not confirm that the printer physically produced a readable label.

## 💾 Export files

- **PDF:** One image-only page. The PDF `MediaBox` matches the paper dimensions in PDF points; the embedded image retains the selected output pixel dimensions.
- **PNG:** The output canvas is stored at the chosen pixel dimensions with pixels-per-meter metadata derived from 203, 300, or 600 DPI.
- **SVG for designs:** An SVG document with the output raster embedded. It retains the physical page size but is not editable vector artwork.
- **ZPL for designs:** Raster `^GFA` generated from the rendered canvas, rotated 90° when the design uses rotated printing. The printer must support ZPL and receive it through a raw queue.

The export is produced from the full processing pipeline, not from a screenshot of the preview widget. The original input file remains untouched. Output is written through a temporary file and renamed into place after the write completes.

## 🔒 Settings, privacy, and limits

Preferences are saved as JSON in the user configuration directory selected by the [`directories`](https://docs.rs/directories/) crate. They include recent **file paths**, the last printer and media choice, paper and layout controls, copy count, and related options. Window state is handled by eframe's persistence support. Imported document content is processed locally; ThermalPrint does not upload labels or contact marketplaces.

Safety limits include a 256 MB input-file limit, a 45-megapixel page/image limit, and a 36-megapixel output limit. These bounds reduce accidental memory exhaustion but are not a hardened sandbox for untrusted documents. PDFium is a native shared library when used; Poppler utilities are an external runtime fallback. Encrypted or damaged PDFs may need to be re-exported before import.

Other current limits:

- Automatic extraction can mistake a large instruction block for another candidate, or miss a border with little whitespace. Review every proposal.
- A PDF page is rasterized at 300 DPI. Details already missing from the source cannot be recovered.
- The preview cannot predict physical printer calibration, heat, driver margins, or carrier scanner behavior.
- Printer capabilities depend on what the CUPS queue advertises; the app does not install or repair drivers.
- The queue is saved as you work. After the app closes, the next start opens on Home and offers to **Restore** or **Discard** it; restored labels keep their crops but must be reviewed again, and files that were moved or deleted are left out.
- There is no imported-barcode decoder, marketplace integration, or automatic download feature yet (the watch folder picks up files you download yourself). Designer ZPL is raster based and requires a compatible raw queue.


## Saved label files

Installed packages register `.thermalprint` files as **ThermalPrint label designs**.
Double-click a saved design to launch ThermalPrint directly in Label Designer.
PDFs and images continue to open in Import & Convert. You can also drop a single
`.thermalprint` file onto ThermalPrint to open it in the Designer.

When a design has unsaved changes, closing the app, creating a new label,
choosing a template, or opening another design offers **Save**, **Discard**, and
**Cancel**. Cancelling or a failed save preserves the current design.

Select an object in Label Designer to reveal its handles. Drag the round handle
above it to rotate freely around its center; hold **Shift** to snap to 15° steps.
The **Rotation** field accepts precise angles, including fractional degrees.
The corner handle resizes along the rotated object's own axes. Rotation is
included in saved designs, previews, printing, and exports.
