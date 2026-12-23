"""Generate the SoftQuick app icon (terracotta seal + cream branch constellation)."""
from PIL import Image, ImageDraw

S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# Soft vertical gradient inside a rounded square, supersampled then reduced.
top = (178, 101, 77)
bottom = (150, 77, 58)
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((86, 86, S - 86, S - 86), radius=238, fill=255)
grad = Image.new("RGBA", (S, S))
gp = grad.load()
for y in range(S):
    t = max(0.0, min(1.0, (y - 86) / (S - 172)))
    c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
    for x in range(S):
        gp[x, y] = (*c, 255)
img = Image.composite(grad, img, mask)
d = ImageDraw.Draw(img)

cream = (255, 247, 232, 255)
soft = (255, 247, 232, 205)
# Branch trunk and two shoots.
d.line([(322, 560), (558, 560)], fill=cream, width=58)
d.line([(558, 560), (558, 350)], fill=cream, width=58)
d.line([(558, 560), (676, 718)], fill=cream, width=58)
# Rounded joints.
for x, y, r in [(558, 560, 29), (558, 350, 29), (676, 718, 29)]:
    d.ellipse((x - r, y - r, x + r, y + r), fill=cream)
# Three glowing nodes: left / upper / lower right.
for (x, y, r) in [(280, 560, 96), (558, 286, 104), (718, 744, 88)]:
    d.ellipse((x - r, y - r, x + r, y + r), fill=cream)
# Delicate highlight on the upper node ring.
d.ellipse((558 - 58, 286 - 58, 558 + 58, 286 + 58), outline=soft, width=15)

small = img.resize((256, 256), Image.LANCZOS)
small.save("assets/app.ico", format="ICO", sizes=[(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (24, 24), (16, 16)])
small.save("assets/logo.png")
print("generated assets/app.ico and assets/logo.png")
