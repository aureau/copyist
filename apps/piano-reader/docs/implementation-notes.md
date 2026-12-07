# Implementation notes

## Copyist and source identity

The app lives under `apps/piano-reader` in the local Copyist clone. Both Copyist crates resolve from the same workspace checkout, based on `6ba6e585f749c9b2d16d112c6d9dc3d82ed1b7b0`. The cache records the patch as `+pdfsources.2`, adapter version 2, and schema version 1. The repository includes Copyist’s source and license files. [Pinned upstream revision](https://github.com/fermata-music/copyist/commit/6ba6e585f749c9b2d16d112c6d9dc3d82ed1b7b0)

Inside-notehead labels use the existing exact source binding and the printed glyph’s width, filled or hollow classification, and a height budget based on staff spacing. They scale with the original PDF so stems, flags, and open noteheads stay visible. Conventional oval noteheads with verified geometry get the overlay.

The importer calls `fm_vector::read_pdf_review`. The review’s original marks lose voice and event identity. In a review, the vector writer attaches a transient token to the exact note it emits after extraction resolves voices and forms chords. Each mark carries the matching pitch slot of that writer event. The FMN parser records the token on the final event arena entry after Copyist’s text repairs and bar joining. Removing a note along the way removes its token. The application reads the normal, stripped FMN. The adapter uses Copyist’s tie pairing and `sound::heard`. Cargo resolved one `fm-score` instance and enabled its `read` feature through `fm-transcribe`.

A point must resolve through source slots to become selectable. An identical printed point shared by verified voices binds to both only when their written position, pitch, part, and drawn staff agree. Conflicts keep diagnostic candidates. Pointer proximity chooses among already classified marks. The printed notehead remains independently selectable even when its semantic note is a tie continuation.

## Time, pages, and cache

The adapter uses exact reduced fractions in quarter-note units and measures from `sound::bar_length`. It builds one exclusive-end span for an ordinary tie chain. For a tie starting in a grace note, the first ordinary note starts the held display. The UI indexes these spans and uses BigInt for positions. The keyboard distinguishes drawn staves and can show overlapping contributions on one key.

PDF.js receives the exact imported bytes as a separate binary response. It loads its engine, worker, and font assets from the local build. For ordinary zero-origin, unrotated pages at PDF user unit 1, Hayro and PDF.js use the same effective, top-left visible page origin. The overlay scales page points into CSS pixels. Device scaling applies only to the canvas backing store. The viewer disables hit targets when the layout check fails, retains the rendered page, and surfaces an issue.

The cache lives in the platform app cache directory under `scores`. It keys on PDF bytes, Copyist revision and patch, adapter and schema, and extraction options. Records are checked for canonical fractions, identity and references, valid geometry, and MIDI bounds. Writes replace cache records atomically. Eviction keeps up to 16 recent writes and 128 MiB total, with a 64 MiB limit per record. Copyist refusals can open structurally readable PDFs in preview mode and are excluded from the score cache.

## Fixtures and results

| Input | Exact | Ambiguous | Unmatched | Evidence |
| --- | ---: | ---: | ---: | --- |
| Copyist Small | 23 | 0 | 0 | One page, five measures, zero review questions, G2 held through four treble notes |
| Voice Study | 20 | 0 | 0 | Repeated C pitches in two voices, chord, cross-bar tie, triplet offsets |
| Flute and Piano | 12 | 0 | 0 | Two parts with independent held keys |
| Voices With Hidden Time | 15 | 0 | 0 | The upper staff of measure 2 was unread. Bass remains available and the gap has its own region |
| Injected source conflict after Small extraction | 22 | 1 | 0 | Adapter test with two verified events at one screen point. The conflict has candidate IDs and no selectable note IDs |

The three original study PDFs are in `fixtures/` with their LilyPond 2.24.4 sources. Voice Study is the designated two-voice/repeated-pitch fixture. Voices With Hidden Time intentionally hides a stem in a multi-voice passage. Copyist refused that staff-bar before emitting marks for it. The injected conflict exercises the ambiguous-association path. The referenced user piano PDF was not available in the attachment directory.

## Verification and boundaries

- `cargo run --release --locked -p fm-vector --example review -- crates/fm-vector/tests/fixtures/small.pdf --count` opened the original fixture with zero questions or unread bars.
- `cargo run --release -p piano-reader-core --example import -- crates/fm-vector/tests/fixtures/small.pdf --json` produced the normalized baseline. Fixture imports took roughly 3–5 ms in optimized Windows runs for PDFs of 22–42 kB.
- `cargo test --release -p piano-reader-core -p fm-score -p fm-vector --lib` passed 12 adapter, 303 score, and 352 vector tests. `cargo tree --locked -e features -i fm-score` verified the dependency graph. Seven review tests also passed with the vector serde feature enabled.
- `npm run build` passed TypeScript checking and the frontend production build. `npm test` passed six tests. `npm run tauri -- build --no-bundle` built the Windows executable with Cargo in offline mode.
- `cargo test --release --locked -p piano-reader --bin piano-reader` passed the stale-import test. The packaged Windows workflow used the native picker and WebView2 pointer clicks. It verified single- and two-page viewing, zoom and 100% and 150% device scaling, held keys and ties, part isolation, a cache hit, an unread staff, and preview or overlay suppression for offset crop, rotation, a blank PDF, and a raster score. With external traffic blocked by a loopback discard proxy, the run recorded zero remote requests. In one run, 11 clicks and steps reached the observed DOM mutation in 0.7–1.6 ms. `workflow.png` shows B4 selected over held G2.

The two-page copy of Small resolved 46/0/0 exact, ambiguous, and unmatched marks. The offset-crop copy resolved 23/0/0 in the semantic reader and displayed the PDF with note targets disabled. Rotation and raster/blank previews had zero semantic marks.

The reader relies on Copyist’s engraved PDF support. Unsupported glyphs, complex voice layouts, and unread bars can yield incomplete readings. The overlay is conservatively disabled on rotated and offset-crop pages. Simultaneous local meters disable shared written context.

## Phase 2 playback

The transport follows written order from a clicked notehead, practice position, or seek position. It uses one monotonic clock with an adjustable 20–300 quarter-note BPM. With sound off the clock uses Performance timing. With sound enabled it uses Web Audio’s `AudioContext.currentTime`. Tempo and clock-source changes anchor the current quarter position before continuing. [Web Audio API clock](https://www.w3.org/TR/webaudio/#dom-baseaudiocontext-currenttime)

The playback index includes measure starts, ordinary written noteheads, tie continuations, and the exact span endpoints. The PDF uses mapped source marks at those frames and the keyboard reads the corresponding held spans. The audio scheduler looks ahead 120 ms and gives each span its own sample voice. The app loads 30 bundled Salamander Grand Piano recordings when Sound is first enabled. It repitches the nearest sample for intervening keys and uses a short release when the notated span ends. The instrument uses a single recorded touch per sample. [Sample credits](../public/instruments/grand/ATTRIBUTION.md) Pause and Stop release voices. Seek, a live tempo change, and the switch to audio invalidate scheduled voices and start a fresh local tone for any span still held at the new anchor. Changing parts pauses at the current position. Replacing the score stops playback and resets the position.

`npm test` passed 12 tests after the transport changes, and `npm run tauri -- build --no-bundle` rebuilt the Windows release offline. On the packaged app, live pointer and seek actions exercised pause, stop, direct cueing, playback at 120 BPM, live tempo change, natural ending, and replay. The first quarter-note highlight changed 504 ms after Play in one run. A Web Audio analyser observed a generated waveform. The cross-bar tie remained a single voice, and pause and mute silenced the output. The test reopened another PDF and recorded zero remote requests. `playback.png` captures the packaged app during playback.

The sampled-piano release passed all 14 frontend tests and the packaged Windows playback check. WebView2 decoded all 30 files from the app bundle and emitted a piano waveform. The E5 tie used one sample voice across its barline, and audio stopped on pause, mute, and document replacement. The run recorded zero remote requests.

Repeat and jump expansion, printed tempo maps, measure looping, and performed grace timing remain subsequent work.
