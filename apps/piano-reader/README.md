# Copyist Piano Reader

Open a sheet music PDF, select a printed notehead, and inspect the keys held at that written position.

- Set **♩ BPM** and press **Play**. The current measure, printed noteheads, and held keys follow playback together. Space toggles playback when focus is outside a control.
- Click a notehead to cue playback from that position. Use the position slider to seek while playing or paused, and **Stop** to return to the beginning.
- Turn on **Sound** for a sampled Yamaha C5 grand piano. [Sample credits](public/instruments/grand/ATTRIBUTION.md) Playback follows written order at the manual quarter-note tempo.
- **Crutches** shows written note names, including sharps and flats. When a notehead is too small for readable text, a larger name appears beside it with a line to the printed note. **Keyboard** lets you hide the piano as you read.
- Left and Right step through attacks and measure starts. Escape clears the selected notehead.

## Run on Windows

Run these commands from the clone root in PowerShell.

~~~powershell
Set-Location .\apps\piano-reader
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
npm ci
npm run tauri -- dev
~~~

The checked-in Rust toolchain is 1.100.0. The Windows build uses x64 MSVC, the Windows SDK, WebView2, and Node 24. To build a local release, run `npm run tauri -- build --no-bundle` in the same directory. Launch `target\release\piano-reader.exe` from the clone root. The released executable renders and reads scores locally.

Use **Open PDF** to try `crates\fm-vector\tests\fixtures\small.pdf` from the clone root. In measure 1, select the third treble note to see B4 selected with G2 held.

![Windows release playing B4 over held G2 at 60 BPM](docs/playback.png)

[Implementation and verification notes](docs/implementation-notes.md)

## Browser preview

Open the [GitHub Pages preview](https://aureau.github.io/copyist/) and choose **Try sample** or **Open PDF**. Crutches starts on, and the keyboard starts hidden on narrow screens. Tap **Play** to hear the grand piano, or switch off **Sound** for silent playback. The browser runs Copyist in a dedicated Web Worker using WebAssembly. The selected file stays on-device, and the browser parses it when opened.

With the pinned Rust toolchain and Node installed, run from `apps/piano-reader`:

~~~sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
npm ci
npm run build:web
~~~

Serve `dist-web/` over HTTP for a local preview. The relative URLs also work in a GitHub Pages project subdirectory.
