# Bandit / desloppify security triage (2026-12-10)

Command: `desloppify scan --rescan`, then
`desloppify show security --status open --top 500 --no-budget`.

Result: **264 open findings, all from one detector (bandit), 0 confirmed
vulnerabilities in this repository's own code.** Breakdown by rule:

| Rule | Count | What it is | Verdict |
|---|---|---|---|
| B101 | 157 | `assert` in test code | Not a vulnerability: tests are not shipped, and asserts are the test mechanism. Bandit's own docs recommend excluding tests. Mostly `experimental/tests/`. |
| B110 | 33 | `try/except/pass` | By design: research/network paths must never raise (documented in AGENTS rules). Failures are logged at debug level. |
| B603/B404/B607 | 38 | `subprocess` import/call/partial path | All calls pass a fixed argument list (`git`, `sys.executable`, `lms`, `pip`); no shell interpolation of user input. One intentional `shell=True` in `scripts/watchdog.py` runs the user's own configured command from `watchdog.json`. |
| B112 | 12 | `try/except/continue` | Parser loops skipping one bad item; intended. |
| B310 | 7 | `urlopen` | Vendor code (`vendor/day_trader_skill`) with fixed `https` URLs. Vendor code is not modified (project rule). |
| B314/B405 | 5 | `xml.etree` on untrusted XML | Vendor code; the engine's own code uses `defusedxml`. |
| B311 | 3 | `random` | Vendor simulation RNG and a seeded test; not used for secrets. |
| B324 | 1 | SHA-1 | Vendor fingerprint of a news item id, not a security hash. |
| B608 | 2 | SQL built with f-strings | `price_store.py` interpolates only internal column names/placeholders and binds values; `valuation_gap.py` now uses a fixed query whitelist. |
| B602 | 1 | `shell=True` | See above: the user's own watchdog command. |
| log_sensitive | 1 | Sensitive data in a log line | False positive: the message says credentials are *missing*; no value is logged. |

Reasons for not mass-suppressing: the score is not evidence, and the list is
reviewable as is. Any future finding outside these categories should be
treated as new.
