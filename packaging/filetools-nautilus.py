"""Context menu entry for Nautilus (needs nautilus-python)."""

import os
import subprocess

from gi.repository import GObject, Nautilus

EXTENSIONS = {
    "png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif", "ico", "avif",
    "mp4", "mkv", "mov", "webm", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts",
    "mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "wma", "aiff", "aif",
    "pdf", "docx", "pptx", "xlsx", "xls", "html", "htm", "epub", "csv", "json", "xml", "txt", "md", "msg", "zip",
}


class FileToolsMenu(GObject.GObject, Nautilus.MenuProvider):
    # Nautilus 4 passes (files); Nautilus 3 passes (window, files).
    def get_file_items(self, *args):
        paths = [file.get_location().get_path() for file in args[-1]]
        if not paths or not all(
            path and os.path.splitext(path)[1][1:].lower() in EXTENSIONS for path in paths
        ):
            return []
        item = Nautilus.MenuItem(name="FileTools::convert", label="Convert with FileTools")
        item.connect("activate", lambda _: subprocess.Popen(["filetools", *paths]))
        return [item]
