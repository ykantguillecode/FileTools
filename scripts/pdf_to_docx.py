"""Convert a PDF to DOCX with pdf2docx.

Runs inside `uv run --with pdf2docx`, so nothing has to be installed globally.
Usage: pdf_to_docx.py INPUT.pdf OUTPUT.docx [FIRST_PAGE] [LAST_PAGE]
"""

import sys

from pdf2docx import Converter


def main() -> int:
    if len(sys.argv) < 3:
        print(
            "usage: pdf_to_docx.py INPUT.pdf OUTPUT.docx [FIRST_PAGE] [LAST_PAGE]",
            file=sys.stderr,
        )
        return 2

    source, target = sys.argv[1], sys.argv[2]
    first = sys.argv[3] if len(sys.argv) > 3 else ""
    last = sys.argv[4] if len(sys.argv) > 4 else ""

    start = max(0, int(first) - 1) if first else 0
    end = int(last) if last else None

    converter = Converter(source)
    try:
        converter.convert(target, start=start, end=end, multi_processing=False)
    finally:
        converter.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
