# Fusion Import attribution

This project derives from **solidcraft-autodesk-import**, copyright (c) 2026
Patrick Demichiel, licensed MIT OR Apache-2.0:
https://github.com/patrickiel/solidcraft-autodesk-import

Baseline: upstream `fusion-history-extrude`, commit `e2689ee`.
The history decoder is experimental. This fork does not claim authorship of
the upstream archive, geometry, sketch, history or verification engines.

Fork additions: Fusion-only package and Russian host-drawn options, independent
preservation of user parameters when history cannot be rebuilt, explicit
geometry-loss policy, cross-platform packaging and documentation.

Upstream documentation remains CC-BY-4.0, attributed to Patrick Demichiel;
see docs/LICENSE.md. Original source license files and notices are retained.

`fusion/ExtractEditableHistory/capture_api.py` is adapted from
https://github.com/acbrazzl/fusion-to-solidcraft, copyright 2026 Total Overwatch
Productions LLC, Apache-2.0. Its NOTICE and LICENSE are kept beside the script.
`tools/fusion_timeline_core.py` is the same project's `timeline_to_solidcraft.py`,
under the same copyright and Apache-2.0 license. Its attribution and license apply
to the sketch and solid command translation used by the experimental component tool.

Fusion and Autodesk are trademarks of Autodesk. This project is independent.
