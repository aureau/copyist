"""Reading the corpora (read only): .mxl (zipped) and plain MusicXML, and the lists of files."""
import glob, io, os, zipfile
import xml.etree.ElementTree as ET

# A corpus is a name (`catalogue`, `real`, `fixtures`: the folder is in the environment variable
# FM_CATALOGUE, FM_REAL, FM_FIXTURES) or a path (a folder, searched below, or one file). No
# folder of this machine is written here.
ENV = {"catalogue": "FM_CATALOGUE", "real": "FM_REAL", "fixtures": "FM_FIXTURES"}
EXTS = ("mxl", "musicxml", "xml")
_BASES = []  # the folders files_of has listed, for short()


def corpus_path(corpus):
    """The folder (or file) a corpus name or path stands for."""
    if corpus in ENV:
        p = os.environ.get(ENV[corpus])
        if not p:
            raise SystemExit(f"corpus {corpus}: set the environment variable {ENV[corpus]} to its folder")
        return p
    if os.path.exists(corpus):
        return corpus
    raise SystemExit(f"corpus {corpus!r} is not catalogue, real, fixtures or a path that exists")


def files_of(corpus):
    base = corpus_path(corpus)
    if os.path.isfile(base):
        _BASES.append(os.path.dirname(os.path.abspath(base)))
        return [base]
    _BASES.append(os.path.abspath(base))
    out = []
    for ext in EXTS:
        out += glob.glob(os.path.join(base, "**", "*." + ext), recursive=True)
    return sorted(set(out))


def read_root(path):
    """The score's root element, or None where the file is not a partwise MusicXML score."""
    try:
        if path.lower().endswith(".mxl"):
            with zipfile.ZipFile(path) as z:
                name = None
                try:
                    c = ET.fromstring(z.read("META-INF/container.xml"))
                    for rf in c.iter():
                        if rf.tag.endswith("rootfile"):
                            name = rf.get("full-path")
                            break
                except KeyError:
                    pass
                if name is None:
                    name = next(n for n in z.namelist() if not n.startswith("META-INF") and n.lower().endswith((".xml", ".musicxml")))
                data = z.read(name)
        else:
            with open(path, "rb") as f:
                data = f.read()
        root = ET.parse(io.BytesIO(data)).getroot()
    except Exception as e:  # noqa
        return None
    return root if root.tag == "score-partwise" else None


def short(path):
    p = os.path.abspath(path)
    for base in _BASES:
        if p.startswith(base + os.sep):
            return os.path.relpath(p, base).replace("\\", "/")
    return os.path.basename(path)
