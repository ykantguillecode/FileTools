"""Put each image on its own A4 page with PyMuPDF.

Runs inside `uv run --with pymupdf`.
Usage: images_to_pdf.py OUTPUT.pdf IMAGE [IMAGE ...]
"""

import sys

import pymupdf

MARGIN = 24.0
A4 = pymupdf.paper_rect("a4")


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: images_to_pdf.py OUTPUT.pdf IMAGE [IMAGE ...]", file=sys.stderr)
        return 2

    target, images = sys.argv[1], sys.argv[2:]
    document = pymupdf.open()

    for path in images:
        with pymupdf.open(path) as image:
            box = image[0].rect
            landscape = box.width > box.height
        if landscape:
            page_width, page_height = A4.height, A4.width
        else:
            page_width, page_height = A4.width, A4.height
        page = document.new_page(width=page_width, height=page_height)
        frame = pymupdf.Rect(MARGIN, MARGIN, page_width - MARGIN, page_height - MARGIN)
        page.insert_image(frame, filename=path, keep_proportion=True)

    document.save(target, deflate=True, garbage=3)
    document.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
