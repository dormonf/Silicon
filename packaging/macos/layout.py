"""Finder layout loaded by dmgbuild."""
import os

app = defines["app"]
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(app, "Contents", "Resources", "Silicon.icns")
background = defines["background"]
window_rect = ((160, 140), (640, 390))
icon_locations = {"Silicon.app": (172, 209), "Applications": (468, 209)}
icon_size = 112
text_size = 14
format = "UDZO"
filesystem = "HFS+"
size = "32m"
