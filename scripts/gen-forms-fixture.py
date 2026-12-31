#!/usr/bin/env python3
"""Generate fixtures/universe-forms (deterministic).

Run from the repo root: python3 scripts/gen-forms-fixture.py .
"""
import json
import os
import shutil
import sys
from xml.sax.saxutils import escape

repo = sys.argv[1]
out = os.path.join(repo, "fixtures", "universe-forms")
src_uni = os.path.join(repo, "fixtures", "universe")
STAMP = "2026-11-13 12:00:00"


def h(prefix, n):
    """13-hex handle: 3-char prefix + 10-digit counter."""
    return f"{prefix}{n:010x}"


def words(body):
    n = 0
    chars = 0
    paras = 0
    for line in body.splitlines():
        s = line.strip()
        if not s or s.startswith("%") or s.startswith("@"):
            continue
        if s.startswith("#"):
            s = s.lstrip("#!").strip()
        paras += 1
        n += len(s.split())
        chars += len(s)
    return n, chars, paras


def heading_of(body):
    for line in body.splitlines():
        for mark, lvl in (("####", "H4"), ("###", "H3"), ("##", "H2"), ("#", "H1")):
            if line.startswith(mark + " ") or line.startswith(mark + "! "):
                return lvl
    return "H0"


class Book:
    def __init__(self, slug, title, prefix):
        self.slug = slug
        self.title = title
        self.prefix = prefix
        self.n = 0
        self.items = []  # dicts
        self.root = self.new_handle()
        self.items.append(dict(handle=self.root, parent=None, type="ROOT", name="Novel", order=0))

    def new_handle(self):
        self.n += 1
        return h(self.prefix, self.n)

    def kids(self, parent):
        return [i for i in self.items if i["parent"] == parent]

    def folder(self, parent, name):
        hd = self.new_handle()
        self.items.append(dict(handle=hd, parent=parent, type="FOLDER", name=name,
                               order=len(self.kids(parent))))
        return hd

    def doc(self, parent, name, body):
        hd = self.new_handle()
        self.items.append(dict(handle=hd, parent=parent, type="FILE", name=name,
                               order=len(self.kids(parent)), body=body))
        return hd

    def path_of(self, item):
        return f"{item['parent']}/{item['handle']}"

    def write(self, base):
        d = os.path.join(base, "books", self.slug)
        os.makedirs(os.path.join(d, "content"), exist_ok=True)
        tw = tc = 0
        lines = []
        for it in self.items:
            if it["type"] == "ROOT":
                lines.append(
                    f'    <item handle="{it["handle"]}" parent="None" root="{self.root}" order="0" type="ROOT" class="NOVEL">\n'
                    f'      <meta expanded="yes"/>\n'
                    f'      <name status="s000001" import="i000001">Novel</name>\n'
                    f'    </item>')
            elif it["type"] == "FOLDER":
                lines.append(
                    f'    <item handle="{it["handle"]}" parent="{it["parent"]}" root="{self.root}" order="{it["order"]}" type="FOLDER" class="NOVEL">\n'
                    f'      <meta expanded="yes"/>\n'
                    f'      <name status="s000001" import="i000001">{escape(it["name"])}</name>\n'
                    f'    </item>')
            else:
                w, c, p = words(it["body"])
                tw += w
                tc += c
                lines.append(
                    f'    <item handle="{it["handle"]}" parent="{it["parent"]}" root="{self.root}" order="{it["order"]}" type="FILE" class="NOVEL" layout="DOCUMENT">\n'
                    f'      <meta expanded="no" heading="{heading_of(it["body"])}" charCount="{c}" wordCount="{w}" paraCount="{p}" cursorPos="0"/>\n'
                    f'      <name status="s000001" import="i000001" active="yes">{escape(it["name"])}</name>\n'
                    f'    </item>')
                nwd = (f"%%~name: {it['name']}\n%%~path: {self.path_of(it)}\n%%~kind: NOVEL/DOCUMENT\n"
                       + it["body"])
                with open(os.path.join(d, "content", f"{it['handle']}.nwd"), "w") as f:
                    f.write(nwd)
        count = len(self.items)
        xml = (
            "<?xml version='1.0' encoding='utf-8'?>\n"
            f'<novelWriterXML appVersion="AuthorAssist 0.1.0" hexVersion="0x0" fileVersion="1.5" fileRevision="6" timeStamp="{STAMP}">\n'
            f'  <project id="{self.prefix}aaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" saveCount="1" autoCount="0" editTime="0">\n'
            f"    <name>{escape(self.title)}</name>\n"
            "    <author>Test Author</author>\n"
            "  </project>\n"
            "  <settings>\n"
            "    <status>\n"
            f'      <entry key="s000001" count="{count}" color="#777777" shape="SQUARE">None</entry>\n'
            "    </status>\n"
            "    <importance>\n"
            f'      <entry key="i000001" count="{count}" color="#777777" shape="SQUARE">None</entry>\n'
            "    </importance>\n"
            "  </settings>\n"
            f'  <content items="{count}" novelWords="{tw}" notesWords="0" novelChars="{tc}" notesChars="0">\n'
            + "\n".join(lines) + "\n"
            "  </content>\n"
            "</novelWriterXML>\n")
        with open(os.path.join(d, "nwProject.nwx"), "w") as f:
            f.write(xml)
        toc = ["Table of Contents", "=================", "",
               "File Name                  Class      Layout    Document Label",
               "--------------------------------------------------------------"]
        for it in self.items:
            if it["type"] == "FILE":
                toc.append(f"content/{it['handle']}.nwd  NOVEL      DOCUMENT  {it['name']}")
        with open(os.path.join(d, "ToC.txt"), "w") as f:
            f.write("\n".join(toc) + "\n")
        return d


def level(label, use, numbered=None):
    d = {"label": label, "use": use}
    if numbered is not None:
        d["numbered"] = numbered
    return d


def work(form, levels, **kw):
    w = {"schemaVersion": 1, "form": form, "levels": levels, "lengthScheme": "sfwa"}
    w.update(kw)
    w.setdefault("nodes", {})
    w.setdefault("members", [])
    return w


def write_work(d, w):
    w["nodes"] = dict(sorted(w["nodes"].items()))
    with open(os.path.join(d, "work.json"), "w") as f:
        f.write(json.dumps(w, indent=2) + "\n")


def prose(n, seed):
    base = ("The tide came in under the pier and the gulls rose over the salt flats "
            "while the lamps along the harbor wall went out one by one").split()
    out = []
    for i in range(n):
        out.append(base[(i + seed) % len(base)])
    text = " ".join(out)
    return text[0].upper() + text[1:] + "."


if os.path.exists(out):
    shutil.rmtree(out)
os.makedirs(out)
for sub in ["patches/pending", "patches/accepted", "patches/rejected", "chats/imported",
            "compendium/characters", "compendium/locations", "compendium/objects",
            "compendium/lore", "compendium/custom"]:
    os.makedirs(os.path.join(out, sub), exist_ok=True)
    if not sub.startswith("compendium/characters"):
        open(os.path.join(out, sub, ".gitkeep"), "w").close()
shutil.copy(os.path.join(src_uni, ".gitignore"), os.path.join(out, ".gitignore"))
with open(os.path.join(out, "patches", "log.jsonl"), "w") as f:
    pass
with open(os.path.join(out, "chats", "index.json"), "w") as f:
    f.write(json.dumps({"schemaVersion": 1, "sessions": []}, indent=2) + "\n")
with open(os.path.join(out, "lease.json"), "w") as f:
    f.write(json.dumps({"schemaVersion": 1, "deviceId": "", "name": "", "until": ""}, indent=2) + "\n")

books = []

# --- short story: title page, scenes at root
ss = Book("salt-lines", "Salt Lines", "a01")
ss.doc(ss.root, "Salt Lines", "#! Salt Lines\n\n")
s1 = ss.doc(ss.root, "Low Water", "### Low Water\n\n" + prose(120, 1) + "\n\n")
s2 = ss.doc(ss.root, "High Water", "### High Water\n\n" + prose(140, 5) + "\n\n")
d = ss.write(out)
write_work(d, work("short-story", {
    "group": level("Part", False), "title": level("Title page", True),
    "unit": level("Chapter", False), "scene": level("Scene", True),
    "section": level("Section", False)}))
books.append(ss)

# --- flash: one piece
fl = Book("ash", "Ash", "a02")
fl.doc(fl.root, "Ash", "#! Ash\n\n")
fl.doc(fl.root, "Ash", "### Ash\n\n" + prose(90, 3) + "\n\n")
d = fl.write(out)
write_work(d, work("flash", {
    "group": level("Part", False), "title": level("Title page", True),
    "unit": level("Chapter", False), "scene": level("Piece", True),
    "section": level("Section", False)}))
books.append(fl)

# --- serial: Season folder, Episode H2 docs with H3 scene children.
# Story (outline) order: E1, Flashback, E2, E3. Release order: E1, E2, Flashback, E3.
se = Book("tidewatch", "Tidewatch", "a03")
se.doc(se.root, "Tidewatch", "#! Tidewatch\n\n")
season = se.folder(se.root, "Season One")
e1 = se.doc(season, "The Light Goes Out", "## The Light Goes Out\n\n%Story.hook: the lamp fails\n\n")
e1s = se.doc(e1, "Dusk", "### Dusk\n\n" + prose(200, 2) + "\n\n")
fb = se.doc(season, "Before the Storm", "## Before the Storm\n\n")
fbs = se.doc(fb, "Childhood", "### Childhood\n\n" + prose(180, 7) + "\n\n")
e2 = se.doc(season, "Night Watch", "## Night Watch\n\n")
e2s = se.doc(e2, "Midnight", "### Midnight\n\n" + prose(210, 4) + "\n\n")
e3 = se.doc(season, "Morning", "## Morning\n\n")
e3r = se.doc(e3, "Previously", "### Previously\n\nThe lamp went out and the keeper kept watch.\n\n")
e3s = se.doc(e3, "Dawn", "### Dawn\n\n" + prose(190, 9) + "\n\n")
e3n = se.doc(e3, "Author note", "Thanks for reading this season.\n\n")
d = se.write(out)
write_work(d, work("serial", {
    "group": level("Season", True), "title": level("Title page", True),
    "unit": level("Episode", True, True), "scene": level("Scene", True),
    "section": level("Beat", False)},
    publication={"releaseIndex": 1, "publishedAt": "2026-10-01T14:00:00Z"},
    nodes={
        e1: {"release": {"index": 1, "state": "published", "publishedAt": "2026-10-01T14:00:00Z",
                         "links": [{"label": "Site", "url": "https://example.com/1"}]}},
        e2: {"release": {"index": 2, "state": "published", "publishedAt": "2026-10-08T14:00:00Z"}},
        fb: {"release": {"index": 3, "state": "published", "publishedAt": "2026-10-15T14:00:00Z"}},
        e3: {"release": {"index": 4, "state": "scheduled", "scheduledAt": "2026-12-01T14:00:00Z"}},
        e3r: {"role": "recap", "recapOf": [e2, fb]},
        e3n: {"role": "author-note"},
    }))
books.append(se)

# --- written-as-one collection: Story folders (role story)
wc = Book("harbor-tales", "Harbor Tales", "a04")
wc.doc(wc.root, "Harbor Tales", "#! Harbor Tales\n\n")
st1 = wc.folder(wc.root, "The Ferryman")
wc.doc(st1, "Crossing", "### Crossing\n\n" + prose(150, 6) + "\n\n")
st2 = wc.folder(wc.root, "The Net Mender")
wc.doc(st2, "Knots", "### Knots\n\n" + prose(160, 8) + "\n\n")
wc.doc(st2, "Mending", "### Mending\n\n" + prose(130, 10) + "\n\n")
d = wc.write(out)
write_work(d, work("collection", {
    "group": level("Story", True), "title": level("Title page", True),
    "unit": level("Chapter", True, True), "scene": level("Scene", True),
    "section": level("Section", True)},
    collectionKind="written-as-one",
    nodes={st1: {"role": "story"}, st2: {"role": "story"}}))
books.append(wc)

# --- compiled collection: front matter only, members reference works
cc = Book("ember-stories", "Ember Sea Stories", "a05")
cc.doc(cc.root, "Ember Sea Stories", "#! Ember Sea Stories\n\n")
intro = cc.doc(cc.root, "Introduction", "#! Introduction\n\nThese stories share one sea.\n\n")
d = cc.write(out)
write_work(d, work("collection", {
    "group": level("Part", False), "title": level("Title page", True),
    "unit": level("Story", False), "scene": level("Scene", False),
    "section": level("Section", False)},
    collectionKind="compiled",
    nodes={intro: {"role": "front-matter"}},
    members=[{"bookId": "salt-lines"}, {"bookId": "ash", "titleOverride": "Ash (flash)"}]))
books.append(cc)

uni = {
    "schemaVersion": 1,
    "id": "fixture-forms",
    "name": "Forms",
    "createdAt": "2026-11-13T12:00:00Z",
    "updatedAt": "2026-11-13T12:00:00Z",
    "books": [
        {"id": b.slug, "slug": b.slug, "title": b.title, "order": i + 1, "path": f"books/{b.slug}"}
        for i, b in enumerate(books)
    ],
    "compendiumTypes": ["character", "location", "object", "lore"],
    "compendiumFolders": {"character": "characters", "location": "locations",
                          "object": "objects", "lore": "lore"},
    "settings": {"generateStubNotes": False, "commitChats": "research",
                 "defaultModel": {"provider": "xai", "id": "grok-4"}},
}
with open(os.path.join(out, "universe.json"), "w") as f:
    f.write(json.dumps(uni, indent=2) + "\n")

# Keeper progression: from Dusk (E1) "keeper"; from Childhood (flashback,
# earlier story time but released third) "apprentice" applies before E1 in
# story order; from Dawn (E3, unpublished) "missing".
keeper = {
    "schemaVersion": 1,
    "id": "wren",
    "type": "character",
    "name": "Wren",
    "slug": "wren",
    "includeInAi": True,
    "nwd": "compendium/characters/wren.nwd",
    "fields": {"role": "stranger"},
    "progressions": [
        {"id": "p-dusk", "field": "role", "value": "keeper",
         "appliesFrom": {"bookId": "tidewatch", "sceneHandle": e1s}},
        {"id": "p-dawn", "field": "role", "value": "missing",
         "appliesFrom": {"bookId": "tidewatch", "sceneHandle": e3s}},
        {"id": "p-child", "field": "age", "value": "child",
         "appliesFrom": {"bookId": "tidewatch", "sceneHandle": fbs}},
        {"id": "p-grown", "field": "age", "value": "grown",
         "appliesFrom": {"bookId": "tidewatch", "sceneHandle": e2s}},
    ],
}
with open(os.path.join(out, "compendium", "characters", "wren.json"), "w") as f:
    f.write(json.dumps(keeper, indent=2) + "\n")
with open(os.path.join(out, "compendium", "characters", "wren.nwd"), "w") as f:
    f.write("%%~name: Wren\n%%~kind: CHARACTER/NOTE\n# Wren\n\nThe lamp keeper.\n")

with open(os.path.join(out, "SOURCE.txt"), "w") as f:
    f.write("""AuthorAssist universe fixture: forms (epic #153).

This is a universe, not only a 1.5 book. Every book is a FileFormatSpec 1.5
project (fileRevision 6) with a books/<slug>/work.json sidecar.

- salt-lines: short story (title page, scenes at the root)
- ash: flash (one piece)
- tidewatch: serial. Season folder, Episode H2 documents with Scene children.
  Story (outline) order is E1, Flashback, E2, E3. Release order is
  E1, E2, Flashback, E3. E3 holds a recap document (recapOf E2 and the
  flashback) and an author note.
- harbor-tales: collection written as one (story-role folders)
- ember-stories: compiled collection (front matter only, members salt-lines and ash)

compendium/characters/wren.json carries progressions keyed by scene handle
only (no sceneOrder), so story-time must resolve them by handle.

Generated by scripts/gen-forms-fixture.py. Handles are fixed. Do not hand-edit counts.
""")
print("ok", out)
print(json.dumps({"e1": e1, "e1s": e1s, "fb": fb, "fbs": fbs, "e2": e2, "e2s": e2s, "e3": e3,
                  "e3r": e3r, "e3s": e3s, "e3n": e3n, "st1": st1, "st2": st2, "intro": intro}))
