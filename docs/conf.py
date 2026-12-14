"""Sphinx configuration for the Sonolux documentation."""

import re
import subprocess
import sys
from pathlib import Path

DOCS = Path(__file__).resolve().parent
ROOT = DOCS.parent

# The visualization gallery is generated from presets/*/preset.toml, so it can
# never drift from the presets. Doing it here means Read the Docs needs no
# extra build step.
subprocess.run([sys.executable, str(ROOT / "tools" / "gen_preset_docs.py")], check=True)

# Take the version from the workspace manifest (single source of truth).
_manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
_match = re.search(r'^version\s*=\s*"([^"]+)"', _manifest, re.MULTILINE)
release = _match.group(1) if _match else "0"
version = ".".join(release.split(".")[:2])

project = "Sonolux"
author = "Sonolux contributors"
copyright = "2026, Sonolux contributors. MIT licence"

extensions = [
    "myst_parser",
    "sphinx_copybutton",
]

source_suffix = {".md": "markdown"}
root_doc = "index"
exclude_patterns = ["_build", "Thumbs.db", ".DS_Store", "requirements.txt"]

myst_enable_extensions = ["colon_fence", "deflist", "attrs_inline"]
myst_heading_anchors = 3

# Code in the developer documents (owned by the engineering team) contains
# typographic dashes inside ```rust blocks, which Pygments' strict Rust lexer
# rejects. Highlighting falls back to relaxed mode; that is not worth failing the build for.
suppress_warnings = ["misc.highlighting_failure"]

# Show `$ ` prompts in code blocks without copying them.
copybutton_prompt_text = r"\$ "
copybutton_prompt_is_regexp = True

html_theme = "furo"
html_title = "Sonolux"
html_static_path = ["_static"]
html_css_files = ["sonolux.css"]
html_favicon = "_static/favicon.png"
html_logo = "_static/logo.png"
html_theme_options = {
    "source_repository": "https://github.com/break-everything-dev/sonolux/",
    "source_branch": "main",
    "source_directory": "docs/",
    "light_css_variables": {
        "color-brand-primary": "#0f8f7d",
        "color-brand-content": "#0f8f7d",
    },
    "dark_css_variables": {
        "color-brand-primary": "#5ee0c8",
        "color-brand-content": "#5ee0c8",
    },
}
