"""IP 변경기 아이콘(A. IP 배지) 생성 스크립트

사용법:  python assets/draw_icon.py
결과:    assets/icon.ico (256/128/64/48/40/32/24/20/16px), assets/icon_preview.png

- 48px 이상: 파란 그라데이션 타일 + "IP" + 주고받는 화살표
- 32px 이하: 작은 크기에서 뭉개지지 않게 화살표를 빼고 "IP"를 크게
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter

HERE = Path(__file__).resolve().parent
S = 1024  # 그리기 해상도(축소해서 사용)
FONT = r"C:\Windows\Fonts\segoeuib.ttf"
TOP = (77, 150, 255)
BOTTOM = (25, 78, 204)


def vgradient(c1, c2):
    col = Image.new("RGBA", (1, S))
    for y in range(S):
        t = y / (S - 1)
        col.putpixel((0, y), tuple(int(c1[i] + (c2[i] - c1[i]) * t) for i in range(3)) + (255,))
    return col.resize((S, S))


def tile(inset, radius, shadow):
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([inset, inset, S - inset - 1, S - inset - 1], radius, fill=255)
    if shadow:
        sh = Image.new("RGBA", (S, S), (10, 30, 80, 0))
        sh.putalpha(mask.filter(ImageFilter.GaussianBlur(20)).point(lambda v: int(v * 0.30)))
        img.alpha_composite(sh, (0, 16))
    img.paste(vgradient(TOP, BOTTOM), (0, 0), mask)
    # 위에서 아래로 사라지는 부드러운 광택
    gloss = vgradient((255, 255, 255), (255, 255, 255))
    ga = Image.new("L", (1, S))
    for y in range(S):
        ga.putpixel((0, y), max(0, int(46 * (1 - y / (S * 0.55)))))
    gloss.putalpha(Image.composite(ga.resize((S, S)), Image.new("L", (S, S), 0), mask))
    img.alpha_composite(gloss)
    return img


def centered_text(d, text, size, cy):
    f = ImageFont.truetype(FONT, size)
    bb = d.textbbox((0, 0), text, font=f)
    w, h = bb[2] - bb[0], bb[3] - bb[1]
    d.text(((S - w) / 2 - bb[0], cy - h / 2 - bb[1]), text, font=f, fill="white")


def arrow(d, x1, x2, y, color, thick, head, to_right):
    if to_right:
        d.rectangle([x1, y - thick / 2, x2 - head, y + thick / 2], fill=color)
        d.polygon([(x2, y), (x2 - head * 1.15, y - head * 0.8), (x2 - head * 1.15, y + head * 0.8)], fill=color)
    else:
        d.rectangle([x1 + head, y - thick / 2, x2, y + thick / 2], fill=color)
        d.polygon([(x1, y), (x1 + head * 1.15, y - head * 0.8), (x1 + head * 1.15, y + head * 0.8)], fill=color)


def full():
    img = tile(inset=34, radius=230, shadow=True)
    d = ImageDraw.Draw(img)
    centered_text(d, "IP", 470, 380)
    arrow(d, 250, 774, 690, (255, 255, 255, 255), 58, 96, True)
    arrow(d, 250, 774, 830, (196, 224, 255, 255), 58, 96, False)
    return img


def small():
    img = tile(inset=0, radius=200, shadow=False)
    d = ImageDraw.Draw(img)
    centered_text(d, "IP", 640, 500)
    return img


def main():
    big, sm = full(), small()
    sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    frames = [(big if s >= 40 else sm).resize((s, s), Image.LANCZOS) for s in sizes]
    frames[0].save(HERE / "icon.ico", sizes=[(s, s) for s in sizes], append_images=frames[1:])

    # 미리보기: 밝은/어두운 배경
    pv = Image.new("RGBA", (2 * 560, 300), (243, 244, 246, 255))
    ImageDraw.Draw(pv).rectangle([560, 0, 1120, 300], fill=(32, 32, 32, 255))
    for bx in (0, 560):
        x = bx + 16
        for s in (256, 48, 32, 24, 16):
            im = frames[sizes.index(s)]
            pv.alpha_composite(im, (x, (300 - s) // 2))
            x += s + 26
    pv.convert("RGB").save(HERE / "icon_preview.png")
    print("written:", HERE / "icon.ico")


if __name__ == "__main__":
    main()
