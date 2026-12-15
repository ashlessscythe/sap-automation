# util fixtures

`expected_summary.tsv` is the macro's `UTIL_LX04_SUMMARY` sheet of the run of 2026-12-15 (seven
LX04 variants; the one storage type kept per variant), with the variant names replaced by neutral
ones and the float artefact `81.069999999999993` written as `81.07`. The screen rows the test
feeds in (`tests/util_runner.rs`) are the per-variant label lists the macro kept (type, name,
occupied, empty, usage %, load %), formatted like the LX04 screen (`3,955`, `0.00`).
