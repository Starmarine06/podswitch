"""Draws assets/podswitch.ico (run once; the .ico is committed)."""
from PIL import Image, ImageDraw

S = 512
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((16, 16, S - 16, S - 16), radius=110, fill=(24, 28, 40, 255))
# two arrows swapping sides
white, accent = (245, 247, 250, 255), (52, 199, 120, 255)
d.rounded_rectangle((100, 170, 340, 214), radius=20, fill=white)
d.polygon([(330, 120), (330, 264), (420, 192)], fill=white)
d.rounded_rectangle((172, 298, 412, 342), radius=20, fill=accent)
d.polygon([(182, 248), (182, 392), (92, 320)], fill=accent)
img.save("assets/podswitch.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
img.save("assets/icon-512.png")
