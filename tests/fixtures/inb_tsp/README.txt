inb_tsp fixtures (all anonymised; see CLAUDE.md "Data hygiene")

real/raw_zmdesnr.txt   first 1500 data rows of the ZMDESNR user-activity information export of
                       2026-12-01 (layout u_activity, 13 columns). Byte-exact: UTF-8, CRLF, leading
                       empty column, the last rows lack the Time Stamp field. Do not re-encode.
                       Anonymised: serials (order preserving, parents follow), plants PL01..PL11,
                       customers, users TESTUSRnnn, bins (digits permuted, EP -> XP).
                       Rows edited AFTER anonymising to exercise the rules: 6 rows of PL02 became
                       PL90 (excluded plant), 3 rows have sloc 0007, the last 100 rows are dated
                       2026-11-30, bins RT-01 / 09RT-1-001 / FLOOR / ANCH-1 with set users and times
                       (ignore prefixes, prefix-vs-substring, the dedup window anchor).
expected_*.tsv         computed by an independent script, cross-checked against inb_rs (with its
                       substring ignore_bins) - identical Filtered_Data/Pivot. Rules of the golden
                       test: exclude PL90, ignore XA-, XB-, RT, FLOOR (prefix), sloc 4/11, 60 s.
