"""Packs the 35 Type 1 fonts of stet into fonts.lzma: python pack-fonts.py <folder with the .t1 files> fonts.lzma
A Type 1 font is scrambled (Adobe Type 1 Font Format, chapter 7), and scrambled data cannot be packed.
So the two layers are taken off here and put back, bit for bit, by embedded_resources.rs."""
import glob, lzma, os, re, struct, sys
MARK = re.compile(rb" (\d+) (?:RD|-\|) ")

def off(b, r):
    o = bytearray()
    for c in b: o.append(c ^ r >> 8); r = (c + r) * 52845 + 22719 & 65535
    return bytes(o)
def on(b, r):
    o = bytearray()
    for p in b: c = p ^ r >> 8; o.append(c); r = (c + r) * 52845 + 22719 & 65535
    return bytes(o)
def glyphs(p, f):
    out, k = bytearray(), 0
    while m := MARK.search(p, k): n = m.end() + int(m[1]); out += p[k:m.end()] + f(p[m.end():n], 4330); k = n
    return bytes(out + p[k:])

out = bytearray()
for f in sorted(glob.glob(sys.argv[1] + "/*.t1")):
    b = open(f, "rb").read()
    i = b.index(b"eexec") + 6
    j = len(b[:b.rindex(b"cleartomark")].rstrip(b"0\r\n \t"))
    p = glyphs(off(b[i:j], 55665), off)
    assert b[:i] + on(glyphs(p, on), 55665) + b[j:] == b, f
    n = os.path.basename(f).encode()
    out += struct.pack("<B", len(n)) + n + struct.pack("<III", i, len(p), len(b) - j) + b[:i] + p + b[j:]
best = min((lzma.compress(out, lzma.FORMAT_ALONE, filters=[{"id": lzma.FILTER_LZMA1, "preset": 9 | lzma.PRESET_EXTREME, "dict_size": 1 << 23, "lc": lc, "lp": 0, "pb": pb}]) for lc in (0, 3, 4) for pb in (0, 2)), key=len)
open(sys.argv[2], "wb").write(best)
print(len(out), "->", len(best))
