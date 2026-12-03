"""Tests of check.py's lone ends: a span's end said alone in the .fmn (`(:open`, `):end`, `~:open`,
`~:end`, `-gliss:open`, `-gliss:end`, `-trstart:open`, `-trstop:end`, `\\<:open`, `\\>:open`, `\\!:end`,
`--:open`, `\\--:end`, `\\8va:open`, `\\loco:end`) is a start with no stop or a stop with no start in
the MusicXML, and check.py accepts it with `--fmn` only where the .fmn beside the file says it.

  python -I -m unittest          (from tools/validate)
  python -I tools/validate/test_check.py

The MusicXML is compiled from the small texts below by the compiler (the built
`target/release/examples/compile`, else `cargo run --release -p fm-transcribe --example compile`;
COMPILE names another), so the tests hold the validator and the compiler to agreeing."""
import os, re, shutil, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(HERE))
HEAD = 'title: Test\npart V "Voice" voice\npart P "Piano" piano\nkey 0 major\ntime 4/4\n'


def compiler():
    named = os.environ.get("COMPILE")
    if named:
        return [named]
    for profile in ("release", "debug"):
        for ext in (".exe", ""):
            exe = os.path.join(ROOT, "target", profile, "examples", "compile" + ext)
            if os.path.exists(exe):
                return [exe]
    return ["cargo", "run", "-q", "--release", "-p", "fm-transcribe", "--example", "compile", "--"]


def compile_fmn(folder, name, text):
    """`folder/name.fmn` written, and compiled to `folder/name.musicxml`."""
    fmn, xml = os.path.join(folder, name + ".fmn"), os.path.join(folder, name + ".musicxml")
    with open(fmn, "w", encoding="utf-8") as f:
        f.write(text)
    r = subprocess.run(compiler() + [fmn, xml], cwd=ROOT, capture_output=True, text=True)
    if r.returncode != 0:
        raise AssertionError(f"{name} does not compile: {r.stdout}{r.stderr}")
    return xml


def unsaid(text):
    """The text with every `:open`, `:end` and `:alone` taken out (the same MusicXML, no longer said)."""
    return re.sub(r":(open|end|alone)", "", text)


def errors(path, fmn):
    return [(kind, msg) for level, kind, msg in check.check(path, fmn).found if level == "error"]


# kind (as check.py names it), the bar's lines, how many each of its starts and its stops
CASES = {
    "slur": "V: c5/4(:open d5 e5):end f5\n",
    "tie": "V: c5/4~:open d5 e5~:end f5\n",
    "glissando": "V: c5/4-gliss:open d5 e5-gliss:end f5\n",
    "trill line": "V: c5/4-trstart:open d5 e5-trstop:end f5\n",
    "wedge": "P.1: \\<:open c5/4 d5 e5 \\!:end f5\nP.2: \\>:open c3/2 d3 \\!:alone\n",
    "dashes": 'V: _"cresc."--:open c5/2 \\--:end d5/2\n',
    "bracket": 'V: _"x"--:open:solid:down c5/2 \\--:end:up d5/2\n',
    "octave-shift": "P.1: \\8va:open c5/4 d5 \\loco:end e5 f5\nP.2: \\15mb:open c3/2 d3\n",
}


class LoneEnds(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.mkdtemp(prefix="check-test-")

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.dir, ignore_errors=True)

    def build(self, name, bars):
        """The bars (each a body of lines) compiled with the .fmn beside the MusicXML."""
        text = HEAD + "".join(f"bar {i + 1}\n{b}" for i, b in enumerate(bars))
        return compile_fmn(self.dir, name, text), text

    def swapped(self, xml, text, name):
        """A copy of the MusicXML with the fmn beside it changed to `text`."""
        out = os.path.join(self.dir, name + ".musicxml")
        shutil.copy(xml, out)
        with open(os.path.splitext(out)[0] + ".fmn", "w", encoding="utf-8") as f:
            f.write(text)
        return out

    def test_each_kind_said_alone_is_accepted_with_the_fmn(self):
        for kind, body in CASES.items():
            with self.subTest(kind=kind):
                xml, _ = self.build("said_" + kind.replace(" ", "_"), [body, "V: c5/1\nP.1: c5/1\nP.2: c3/1\n"])
                self.assertEqual(errors(xml, True), [])

    def test_each_kind_not_said_is_an_error(self):
        for kind, body in CASES.items():
            with self.subTest(kind=kind):
                name = "unsaid_" + kind.replace(" ", "_")
                xml, text = self.build(name, [body, "V: c5/1\nP.1: c5/1\nP.2: c3/1\n"])
                bare = self.swapped(xml, unsaid(text), name + "_bare")
                found = errors(bare, True)
                self.assertTrue(found, "the lone ends went by")
                self.assertEqual({k for k, _ in found}, {kind}, found)
                # (both its ends: a start left open and a stop of none)
                self.assertTrue(all("the .fmn does not say it alone" in m for _, m in found
                                    if "starts while" not in m), found)

    def test_without_the_fmn_it_is_still_an_error_that_says_what_may_be_so(self):
        for kind, body in CASES.items():
            with self.subTest(kind=kind):
                xml, _ = self.build("plain_" + kind.replace(" ", "_"), [body, "V: c5/1\nP.1: c5/1\nP.2: c3/1\n"])
                found = errors(xml, False)
                self.assertTrue(found)
                self.assertEqual({k for k, _ in found}, {kind}, found)
                self.assertTrue(any("legitimate if the .fmn says it alone" in m for _, m in found), found)
                # (and --fmn with no .fmn beside the file reads the same)
                lone = os.path.join(self.dir, "lone_" + kind.replace(" ", "_") + ".musicxml")
                shutil.copy(xml, lone)
                self.assertEqual(errors(lone, True), found)

    def test_one_of_two_said_leaves_the_other_an_error(self):
        # (two slur starts in the bar, the .fmn says one of them)
        xml, text = self.build("two", ["V: c5/4(:open d5(:open e5 f5\n", "V: c5/1\nP.1: c5/1\nP.2: c3/1\n"])
        self.assertEqual(errors(xml, True), [])
        half = self.swapped(xml, text.replace("d5(:open", "d5("), "two_half")
        found = errors(half, True)
        self.assertTrue(found and all(k == "slur" for k, _ in found), found)

    def test_a_said_end_in_another_bar_or_part_does_not_count(self):
        xml, text = self.build("elsewhere", ["V: c5/4(:open d5 e5 f5\n", "V: c5/1\n"])
        moved = text.replace("bar 1\nV: c5/4(:open", "bar 1\nV: c5/4").replace("V: c5/1", "V: c5/1(:open", 1)
        out = self.swapped(xml, moved, "elsewhere_moved")
        kinds = [k for k, _ in errors(out, True)]
        self.assertIn("slur", kinds)           # the open start in bar 1 is not said
        self.assertIn("lone end", kinds)       # what is said in bar 2 is not in the MusicXML
        # (the same in the other part)
        other = self.swapped(xml, text.replace("V: c5/4(:open", "P.1: c5/4(:open"), "elsewhere_part")
        self.assertTrue(errors(other, True))

    def test_what_the_fmn_says_that_the_musicxml_lacks_is_an_error(self):
        xml, text = self.build("lacks", ["V: c5/4 d5 e5 f5\n", "V: c5/1\nP.1: c5/1\nP.2: c3/1\n"])
        self.assertEqual(errors(xml, True), [])
        said = self.swapped(xml, text.replace("c5/4 d5", "c5/4(:open d5", 1), "lacks_said")
        self.assertEqual([k for k, _ in errors(said, True)], ["lone end"])

    def test_chord_ties_are_counted_by_pitch_and_text_is_not_read(self):
        body = ('V: <c5 e5>/4~:open d5 <e5 g5~:end>/4 f5\n'
                'V lyrics: la (:open ta ):end\n'
                'P.1: _"a(:open cresc."--:open c5/2 \\--:end d5/4 e5 # (:open ):end\n'
                'P.1/2: ^"x ):end" c5/1\n')
        xml, text = self.build("chords", [body, "V: <a4 b4>/4~:end d5 e5 f5\nP.1: c5/1\nP.2: c3/1\n"])
        self.assertEqual(errors(xml, True), [])
        self.assertEqual(errors(self.swapped(xml, unsaid(text), "chords_bare"), True) != [], True)

    def test_what_is_read_from_the_fmn(self):
        text = (HEAD + 'bar 1\nV: c5/4(:open d5 ):end e5~:open <c4 e4>/4~:open\nV lyrics: la (:open\n'
                'P.1: \\<:open c4/4 \\>:open d4 \\!:end \\!:alone\nP.2: _"x(:open"--:open c3/1 \\--:end\n'
                'bar 2\nP.2: \\8va:open c3/2 \\loco:end d3 \\--2 # \\!:end\n')
        by_part, order = check.fmn_lone_ends(text)
        self.assertEqual(order, ["V", "P"])
        self.assertEqual(dict(by_part["V"]), {("1", "slur", "start"): 1, ("1", "slur", "stop"): 1,
                                              ("1", "tie", "start"): 3})
        self.assertEqual(dict(by_part["P"]), {
            ("1", "wedge", "start"): 2, ("1", "wedge", "stop"): 2, ("1", "dashes", "start"): 1,
            ("1", "dashes", "stop"): 1, ("2", "octave-shift", "start"): 1, ("2", "octave-shift", "stop"): 1})


class Unchanged(unittest.TestCase):
    """What check.py says of a MusicXML with a lone end and no .fmn to read."""

    def test_a_stop_with_no_start_and_a_start_with_no_stop(self):
        xml = ('<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>x</part-name>'
               '</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>'
               '<time><beats>2</beats><beat-type>4</beat-type></time></attributes>%s</measure></part></score-partwise>')
        note = ('<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice>'
                '<type>quarter</type><notations><slur type="%s" number="1"/></notations></note>')
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "x.musicxml")
            with open(p, "w") as f:
                f.write(xml % (note % "stop" + note % "start"))
            found = errors(p, False)
            self.assertEqual([k for k, _ in found], ["slur", "slur"])
            self.assertIn("slur 1 stops and none is open", found[0][1])
            self.assertIn("slur 1 never stops", found[1][1])
            # (with --fmn and no .fmn beside it, the same)
            self.assertEqual(errors(p, True), found)
            # (and a pair is no error)
            with open(p, "w") as f:
                f.write(xml % (note % "start" + note % "stop"))
            self.assertEqual(errors(p, False), [])


if __name__ == "__main__":
    unittest.main()
