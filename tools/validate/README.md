# Checking the MusicXML the `.fmn` compiler writes

Four checks, none of them part of `cargo test` unless asked for:

- `python -I tools/validate/check.py FILE|FOLDER... [--fmn] [--all]`: a structural check with no
  dependency: the order and names of elements, listed values, each bar's arithmetic, each
  length against its type, every start with its stop (ties, slurs, hairpins, tuplets, ottavas,
  dashes, glissandos, beams), numbers not shared by two things open at once in a part. Errors
  are faults; `note` lines are legal things a reading program may stumble on.
- `python tools/validate/xsdcheck.py XSD_DIR FILE.musicxml...`: validation against the MusicXML
  4.0 schema. It needs the Python package `xmlschema` (`pip install xmlschema`) and a folder
  holding `musicxml.xsd`, `xlink.xsd` and `xml.xsd`: the three files of the `schema/` folder of
  https://github.com/w3c/musicxml (release 4.0). The schema is not kept in this repository.
- `python -I tools/validate/trip.py IN_FOLDER BACK_FOLDER` then `python -I
  tools/validate/compare.py IN_FOLDER BACK_FOLDER [--kind K] [--only NAME] [--all]`: the round
  trip. MuseScore 4 (`MUSESCORE` names its executable) imports each file and exports MusicXML
  again; the comparison counts, kind by kind, what was lost and what came back changed (notes,
  lengths, voices, ties, tuplets, time, key, clefs, dynamics, hairpins, slurs, words, ottavas,
  tempo and the rest). A loss is the compiler's fault or the importer's limit: look before
  deciding. `python -I tools/validate/firstbad.py FILE WORK` finds the bar of a file MuseScore
  gives nothing back for.
- `MUSICXML_XSD=XSD_DIR cargo test -p fm-transcribe --test musicxml` compiles the fixtures of
  `crates/fm-transcribe/tests/fixtures` (every feature of the format between them) and runs
  the first two checks on the result (`PYTHON` names the interpreter). Without `MUSICXML_XSD`
  the test only compiles them.

What the compiler's own tests compile can be checked too: `FMN_KEEP=FOLDER cargo test -p
fm-transcribe --lib` keeps every score they compile, with its MusicXML, in FOLDER.

`mx.py` is what the checks share: a part's bars as events with their place in time.
