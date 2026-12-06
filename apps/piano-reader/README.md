# Copyist Piano Reader

Open a sheet music PDF, select a printed notehead, and inspect the keys held at that written position. Left and Right step through attacks and measure starts. Escape clears the selected notehead.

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

![Windows release with B4 selected and G2 still held](docs/workflow.png)

[Implementation and verification notes](docs/implementation-notes.md)
