"""The plugin's icon passes SolidCraft's icon rules.

`solidcraft-cli plugin check` does not look at the icon file, and the app leaves out a refused
icon with only a log line, so these rules (SolidCraft 0.45.0, docs/plugins.md "Icons and
pictures") are checked here.
"""
import json
import os
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLUGIN = os.path.join(ROOT, "inventor-import")

# The `source` values of SolidCraft's icon palette (crates/look/icons/design/palette.toml).
PALETTE = {
    "#34465b", "#e2e8ef", "#b8c3cf", "#8e9faf", "#ffffff", "#6f879c", "#b9ddf8", "#328bd3",
    "#236ead", "#f1d2af", "#c06f00", "#a45000", "#e5d99b", "#a28200", "#826700",
}
TAGS = {"svg", "title", "path", "circle", "defs", "mask", "clipPath", "g"}
NS = "{http://www.w3.org/2000/svg}"


def icon_paths(schema):
    """Every `x-solidcraft-icon` in an input schema."""
    found = []
    if isinstance(schema, dict):
        for key, value in schema.items():
            if key == "x-solidcraft-icon":
                found.append(value)
            else:
                found += icon_paths(value)
    elif isinstance(schema, list):
        for value in schema:
            found += icon_paths(value)
    return found


def rule_breaks(path):
    """What SolidCraft's icon check would refuse in the SVG at `path`."""
    bad = []
    if os.path.getsize(path) > 64 * 1024:
        bad.append("larger than 64 KiB")
    svg = ET.parse(path).getroot()
    if svg.get("viewBox") != "0 0 64 64":
        bad.append("viewBox is not 0 0 64 64")

    def walk(element, in_mask):
        for child in element:
            tag = child.tag.replace(NS, "")
            if tag not in TAGS:
                bad.append("element <%s>" % tag)
            for attr in ("transform", "style", "class"):
                if child.get(attr):
                    bad.append("%s on <%s>" % (attr, tag))
            if tag == "path" and not re.fullmatch(r"[MLCQAZ0-9 .\-]+", child.get("d", "")):
                bad.append("path data other than absolute M L C Q A Z")
            mask = in_mask or tag in ("mask", "clipPath")
            for attr in ("fill", "stroke"):
                value = child.get(attr)
                if value in (None, "none", "currentColor") or value.startswith("url("):
                    continue
                if mask and value in ("white", "black"):
                    continue
                if value.lower() not in PALETTE:
                    bad.append("%s %s is not a palette colour" % (attr, value))
            if child.get("stroke") not in (None, "none"):
                if not child.get("stroke-width"):
                    bad.append("stroke without stroke-width")
                if child.get("stroke-linejoin") != "round" or child.get("stroke-linecap") != "round":
                    bad.append("stroke without round joins and caps")
            walk(child, mask)

    walk(svg, False)
    return bad


class PluginIconTest(unittest.TestCase):
    def test_every_icon_exists_and_passes_the_rules(self):
        manifest = json.load(open(os.path.join(PLUGIN, "plugin.json")))
        entries = manifest["runtime"]["entries"]
        names = [p for e in entries for p in icon_paths(e.get("input_schema", {}))]
        self.assertTrue(names, "the importer entry names no icon")
        for name in names:
            self.assertRegex(name, r"^[A-Za-z0-9._\-]+(/[A-Za-z0-9._\-]+)*\.svg$")
            self.assertNotIn("..", name.split("/"))
            path = os.path.join(PLUGIN, name)
            self.assertTrue(os.path.isfile(path), name + " is not in the package folder")
            self.assertEqual(rule_breaks(path), [], name)

    def test_package_script_ships_the_icons(self):
        script = open(os.path.join(ROOT, "tools", "package-plugin.sh")).read()
        self.assertIn("inventor-import/icons", script)

    def test_package_script_ships_the_licence(self):
        # MIT and Apache-2.0 both ask for their text with every copy of the plugin
        script = open(os.path.join(ROOT, "tools", "package-plugin.sh")).read()
        self.assertIn('cp LICENSE-MIT LICENSE-APACHE "$stage/"', script)


if __name__ == "__main__":
    unittest.main()
