# Draws "Mote Display": an original geometric cap font built from centre-line strokes (MIT, like Mote).
# Regenerate the three weights with: python assets/make_font.py   (needs fonttools)
import math, os, sys
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
WEIGHTS = {'Light': (300, 36), 'Regular': (400, 56), 'Bold': (700, 80)}   # name: (class, stroke)
if len(sys.argv) < 2:   # one process per weight keeps the glyph code simple
    import subprocess
    for name in WEIGHTS: subprocess.run([sys.executable, __file__, name], check=True)
    sys.exit()
STYLE = sys.argv[1]; CLASS, T = WEIGHTS[STYLE]
H = 700; h = T/2; LO, HI = h, H-h; B, A_ = -80, 780
GX = T + 60   # where a stroke detached from the left stem starts   # B/A_: run past the edge, then clip

def arc(cx, cy, r, a, b, n=None):
    n = n or max(8, int(abs(b-a)/5))
    return [(cx+r*math.cos(math.radians(a+(b-a)*i/n)), cy+r*math.sin(math.radians(a+(b-a)*i/n))) for i in range(n+1)]

def normal(p, q):
    dx, dy = q[0]-p[0], q[1]-p[1]; l = math.hypot(dx, dy); return (-dy/l, dx/l)

def offset(pts, d, closed):
    n = len(pts); out = []
    for i, p in enumerate(pts):
        a = normal(pts[i-1], p) if (closed or i > 0) else None
        b = normal(p, pts[(i+1) % n]) if (closed or i < n-1) else None
        a, b = a or b, b or a
        k = max(1 + a[0]*b[0] + a[1]*b[1], 0.12)          # miter, limited
        out.append((p[0]+d*(a[0]+b[0])/k, p[1]+d*(a[1]+b[1])/k))
    return out

def area(c): return sum(c[i-1][0]*c[i][1]-c[i][0]*c[i-1][1] for i in range(len(c)))
def wind(c, clockwise=True): return c if (area(c) < 0) == clockwise else c[::-1]

def clip(c, y, keep_above):
    out = []
    for i, q in enumerate(c):
        p = c[i-1]; ip, iq = (p[1] >= y) == keep_above, (q[1] >= y) == keep_above
        if ip != iq: out.append((p[0]+(q[0]-p[0])*(y-p[1])/(q[1]-p[1]), y))
        if iq: out.append(q)
    return out

def stroke(pts, closed=False, t=T):
    pts = [p for i, p in enumerate(pts) if i == 0 or math.dist(p, pts[i-1]) > 0.5]
    if closed:
        if math.dist(pts[0], pts[-1]) < 0.5: pts = pts[:-1]
        a, b = offset(pts, t/2, True), offset(pts, -t/2, True)
        if abs(area(a)) < abs(area(b)): a, b = b, a
        return [wind(a), wind(b, False)]
    return [wind(offset(pts, t/2, False) + offset(pts, -t/2, False)[::-1])]

L = lambda *p: stroke(list(p))
O = lambda p: stroke(p, True)
dot = lambda x, y, r=max(34, T*0.7): [wind(arc(x, y, r, 0, 360)[:-1])]
stem = lambda x=h: L((x, B), (x, A_))
bar = lambda a, b, y: L((a, y), (b, y))
R = lambda a, b: a + b
def bowl(x0, x, top, bot): r = (top-bot)/2; return L((x0, top), *arc(x, (top+bot)/2, r, 90, -90), (x0, bot))

G = {}  # char: (ink width, contours)
def g(c, w, *parts): G[c] = (w, sum(parts, []))
g('A', 620, L((-20, B), (310, HI+10), (640, B)))
g('B', 500, stem(), bowl(GX, 300, HI, 350), bowl(GX, 320, 350, LO))
g('C', 610, L(*arc(350, 350, 327, 45, 315)))
g('D', 600, stem(), bowl(GX, 250, HI, LO))
g('E', 460, L((460, HI), (h, HI), (h, LO), (460, LO)), bar(GX, 400, 350))
g('F', 450, L((450, HI), (h, HI), (h, B)), bar(GX, 390, 350))
g('G', 677, L(*arc(350, 350, 327, 45, 360), (400, 350)))
g('H', 520, stem(), stem(497), bar(GX, 520-GX, 350))
g('I', T, stem())
g('J', 400, L((400-h, A_), *arc(200, 200, 177, 0, -180)))
g('K', 480, stem(), L((500, 750), (GX+10, 350), (500, -50)))
g('L', 430, L((h, A_), (h, LO), (430, LO)))
g('M', 700, L((h, B), (h, HI), (350, 260), (677, HI), (677, B)))
g('N', 550, L((h, B), (h, HI), (527, LO), (527, A_)))
g('O', 700, O(arc(350, 350, 327, 0, 360)))
g('P', 500, stem(), bowl(GX, 300, HI, 315))
g('Q', 720, O(arc(350, 350, 327, 0, 360)), L((440, 260), (750, -50)))
g('R', 510, stem(), bowl(GX, 300, HI, 315), L((270, 315), (520, B)))
g('S', 440, L(*arc(220, 513.5, 163.5, 25, 270), *arc(220, 186.5, 163.5, 90, -155)))
g('T', 560, bar(0, 560, HI), L((280, B), (280, H-T-55)))
g('U', 560, L((h, A_), *arc(280, 280, 257, 180, 360), (537, A_)))
g('V', 620, L((-20, A_), (310, 0), (640, A_)))
g('W', 900, L((-10, A_), (230, 0), (450, 680), (670, 0), (910, A_)))
g('X', 540, L((0, A_), (540, B)), L((0, B), (540, A_)))
g('Y', 580, L((-20, 750), (290, 350), (600, 750)), L((290, B), (290, 310-T)))
g('Z', 520, L((0, HI), (490, HI), (30, LO), (520, LO)))
g('0', 500, O(arc(250, 450, 227, 0, 180) + arc(250, 250, 227, 180, 360)))
g('1', 250, L((0, 520), (227, HI), (227, B)))
g('2', 480, L(*arc(245, 470, 207, 165, -40), (45, LO), (480, LO)))
g('3', 440, L(*arc(220, 513.5, 163.5, 150, -90), (150, 350)), L((150, 350), *arc(220, 186.5, 163.5, 90, -150)))
g('4', 500, L((380, B), (380, HI+10), (h, 200), (500, 200)))
r5 = ((360-LO)**2 + 175**2) / (2*(360-LO))   # bowl through the stem's foot, resting on the baseline
g('5', 460, L((420, HI), (80, HI), (61, 345)), L(*arc(235, LO+r5, r5, math.degrees(math.atan2(360-LO-r5, -175)) % 360, -150)))
g('6', 460, O(arc(230, 230, 207, 0, 360)), L((370, A_), (53, 340)))
g('7', 470, L((0, HI), (460, HI), (140, B)))
g('8', 420, O(arc(210, 516, 161, 0, 360)), O(arc(210, 189, 166, 0, 360)))
g('9', 460, O(arc(230, 470, 207, 0, 360)), L((90, B), (407, 360)))
for c, (w, cs) in list(G.items()):   # crop everything to the cap height
    G[c] = (w, [k for k in (clip(clip(k, 0, True), H, False) for k in cs) if len(k) > 2])
g(' ', 240); g('.', 68, dot(34, 34)); g(':', 68, dot(34, 180), dot(34, 520)); g(',', 68, L((45, 70), (15, -90)))
g('-', 260, bar(0, 260, 350)); g('|', T, L((h, -60), (h, 760))); g('·', 68, dot(34, 350)); g('/', 360, L((0, -40), (360, 740)))
g('°', 200, O(arc(100, 600, 77, 0, 360))); g('%', 560, O(arc(110, 570, 100, 0, 360)), O(arc(450, 130, 100, 0, 360)), L((60, 0), (500, 700)))
def accent(new, base, kind):
    w, cs = G[base]; m = w/2
    mark = {'´': L((m-25, 770), (m+75, 900)), '~': L((m-110, 780), (m-55, 850), (m+55, 790), (m+110, 860)),
            '¨': dot(m-80, 830) + dot(m+80, 830)}[kind]
    G[new] = (w, cs + mark)
for n, b in zip('ÁÉÍÓÚ', 'AEIOU'): accent(n, b, '´')
accent('Ñ', 'N', '~'); accent('Ü', 'U', '¨')

SB = 70
names = {c: 'u%04X' % ord(c) for c in G}
glyphs, metrics = {}, {}
for c, (w, cs) in [('.notdef', (500, [])), *G.items()]:
    pen = TTGlyphPen(None)
    for k in cs:
        pts = [(round(x+SB), round(y)) for x, y in k]
        pen.moveTo(pts[0]); [pen.lineTo(p) for p in pts[1:]]; pen.closePath()
    n = names.get(c, c); glyphs[n] = pen.glyph()
    metrics[n] = (w+2*SB, min((round(x+SB) for k in cs for x, _ in k), default=0))
cmap = {ord(c): n for c, n in names.items()}
for c, n in names.items():
    if c.lower() != c: cmap[ord(c.lower())] = n
fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder(list(glyphs)); fb.setupCharacterMap(cmap); fb.setupGlyf(glyphs); fb.setupHorizontalMetrics(metrics)
fb.setupHorizontalHeader(ascent=920, descent=-220)
fb.setupNameTable({'familyName': 'Mote Display', 'styleName': STYLE})
fb.setupOS2(sTypoAscender=920, sTypoDescender=-220, usWinAscent=920, usWinDescent=220, sCapHeight=H, usWeightClass=CLASS)
fb.setupPost(); fb.save(os.path.join(os.path.dirname(os.path.abspath(__file__)), f'MoteDisplay-{STYLE}.ttf'))
