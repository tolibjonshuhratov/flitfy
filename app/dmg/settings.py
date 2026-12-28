# Look of the Mac disk image, for dmgbuild. Run from the repository root:
#   dmgbuild -s app/dmg/settings.py -D app=path/to/Flitfy.app Flitfy Flitfy-mac.dmg
app = defines["app"]  # noqa: F821 (given by dmgbuild)
format = "UDZO"
files = [(app, "Flitfy.app")]
symlinks = {"Applications": "/Applications"}
background = "app/dmg/background.png"  # background@2x.png is picked up for Retina
window_rect = ((240, 240), (660, 448))
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
icon_size = 120
text_size = 14
icon_locations = {
    "Flitfy.app": (165, 240),
    "Applications": (495, 240),
    # Only seen by people who show hidden files: out of the window.
    ".background.tiff": (165, 900),
}
