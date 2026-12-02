# NIST PMI test parts

The Inventor parts of the NIST MBE PMI validation and conformance testing project: five Combined
Test Cases (CTC) and six Fully-Toleranced Test Cases (FTC), modelled with semantic PMI (GD&T,
dimensions, datums) after ASME Y14.5 and Y14.41. Saved in Inventor 2021 (`ftc_07` in 2022).

- Source: <https://pages.nist.gov/CAD-PMI-Testing/models.html> (zip
  `NIST-FTC-CTC-PMI-CAD-models.zip`, folder `2021/`; the corpus set `nist-pmi-models` in
  `corpus/inventor/sources.json` records its sha256).
- Licence: public domain. The README in the zip says: "This test system (test cases, CAD models,
  model verification and validation results) was developed at the National Institute of Standards
  and Technology by employees of the Federal Government in the course of their official duties.
  Pursuant to Title 17 Section 105 of the United States Code this test system is not subject to
  copyright protection and is in the public domain. NIST assumes no responsibility for the
  components of the test system for use by other parties and makes no guarantees, expressed or
  implied, about their quality, reliability, or any other characteristic."
  (<https://www.nist.gov/disclaimer>)
- The files are unchanged. They are not covered by this project's licence.

| File | Contains |
|---|---|
| `INV_nist_ctc_01_asme1_2021.ipt` | 5 extrudes, 4 fillets, 2 chamfers, 7 holes, a pattern |
| `INV_nist_ctc_02_asme1_2021.ipt` | 17 extrudes, 12 fillets, 4 mirrors, 28 holes, 6 patterns, a shell |
| `INV_nist_ctc_03_asme1_2021.ipt` | 22 features not imported yet, fillets, chamfers, mirrors, holes |
| `INV_nist_ctc_04_asme1_2021.ipt` | 8 extrudes, 7 fillets, a chamfer, a mirror, 9 holes |
| `INV_nist_ctc_05_asme1_2021.ipt` | 8 extrudes, 3 mirrors, 5 holes, 3 patterns |
| `INV_nist_ftc_06_asme1_2021.ipt` | 6 extrudes, 2 revolves, 9 holes, a mirror, a pattern |
| `INV_nist_ftc_07_asme1_2021.ipt` | a body brought in whole, 40 features not imported yet |
| `INV_nist_ftc_08_asme1_2021.ipt` | 6 extrudes, 4 fillets, 2 mirrors, a hole |
| `INV_nist_ftc_09_asme1_2021.ipt` | an extrude, 6 chamfers, 2 mirrors, a hole |
| `INV_nist_ftc_10_asme1_2021.ipt` | 11 extrudes, 4 fillets, 11 holes, 2 patterns |
| `INV_nist_ftc_11_asme1_2021.ipt` | a revolve and a fillet |

They are not in `tests/starter.json` (most do not rebuild exactly yet); `python3 tools/check.py
tests/fixtures` measures them with the other fixtures. On 2026-11-21: `ftc_11` EXACT, `ftc_07`
IMPORT ONLY, the other nine DIFFERS. The PMI itself is not imported.
