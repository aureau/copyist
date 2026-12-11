# Copyist Piano Reader

Practice piano from the original sheet-music PDF. Click a printed note to see which keys are held, or play through the score at your own tempo with the page and keyboard in sync.

**[Try the web preview](https://aureau.github.io/copyist/)** · **[Download for Windows x64](https://github.com/aureau/copyist/releases/latest/download/piano-reader.exe)** · [Release notes](https://github.com/aureau/copyist/releases/latest)

![A score playing at 60 BPM with B4 highlighted and G2 still held on the piano keyboard](apps/piano-reader/docs/playback.png)

## Quick start

1. Run `piano-reader.exe` and select **Open PDF**. For a first try, download the [sample score](https://raw.githubusercontent.com/aureau/copyist/6ba6e585f749c9b2d16d112c6d9dc3d82ed1b7b0/crates/fm-vector/tests/fixtures/small.pdf).
2. Click a note to inspect it on the 88-key keyboard. Use **←** and **→** to step through the score, with held notes and ties carried through.
3. Turn on **Crutches** to see written note names. Turn off **Keyboard** when you want more room to read.
4. Set **BPM**, then press **Play**. Turn on **Sound** to hear the sampled Yamaha C5 grand piano. Use the slider to seek and **Stop** to return to the beginning.

The Windows app runs offline. Digitally engraved PDFs work best. Scanned pages can be viewed, and unread passages in engraved scores are marked. Playback follows written order.

On your phone, tap **Try sample** to see note names, or tap **Open PDF** to read your own score. Crutches puts larger labels beside small noteheads and links each label to its note. During playback, the view follows the highlighted notes across lines and pages. The browser processes your PDF on-device. [Chord close-up](apps/piano-reader/docs/crutches-readable-labels.png)

## Build and credits

- [Build from source](apps/piano-reader/README.md) · [Implementation and verification](apps/piano-reader/docs/implementation-notes.md)
- The reader is built on [Copyist](COPYIST.md), the open-source PDF notation engine. [Code license](LICENSE.md)
- Grand piano recordings by Alexander Holm. [Sample credits and license](apps/piano-reader/public/instruments/grand/ATTRIBUTION.md)
