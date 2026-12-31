# Security audit, 2026-12-31 (static, offline)

Scope: branch `chore/maintenance-2026-12-31` from `origin/main` (0dd13b0).
No calls to any broker endpoint; no active exploitation. Earlier report:
`../SECURITY_AUDIT_REPORT.md`.

## Tools

| Tool | Result |
|---|---|
| gitleaks (full history, 320 commits) | 6 hits, all false positives (key *names* such as `TRADING212_API_KEY`, an empty `UNSLOTH_API_KEY=` in `api.env.example`). No secret values in history. |
| semgrep p/security-audit + p/python (468 files) | 0 findings |
| cargo audit | 3 vulnerabilities in zbus 5.19.0 / zvariant 5.15.1 (RUSTSEC-2026-0724, -0740, -0741), fixed by lockfile bump. 5 "unmaintained" warnings remain (chrono, ttf-parser, zbus_names, zvariant*), transitive via eframe. |
| pip-audit (requirements.txt) | pillow 13.0.0: CVE-2026-137940, no fixed version published yet. |

## Manual review

| ID | Severity | Location | Issue | Status |
|---|---|---|---|---|
| S1 | Medium | `desktop/portfolio-console/Cargo.lock` | zbus/zvariant D-Bus DoS advisories (Linux accessibility bus) | Fixed (zbus 5.19.2, zvariant 5.15.2) |
| S2 | Low | `investment_engine/day_trader/broker/t212_orders.py` | Path allow-list accepted any suffix after `/api/v0/equity/orders/` (`..`, query, encoded chars). Host was fixed, so same-host only. | Fixed: numeric order id only; regression test `test_order_id_path_must_be_numeric` |
| S3 | Info | `trading212/auth.py` | Read-only client kept unreachable POST/DELETE branches after the non-GET refusal | Removed (behaviour unchanged) |
| S4 | Low | requirements (pillow) | CVE without fix | Open: upgrade when a fixed release exists |
| S5 | Info | updater (`console-core/src/update.rs`) | HTTPS-only, fixed repository, SHA-256 checked, safe archive paths. The checksum sits next to the asset, so it guards against damage, not a compromised release account (documented in code). | Accepted; signing would be the next step |

Checked and found sound: order placement guards (T212 live needs
`T212_LIVE_ORDER_ENABLED=1` and `T212_LIVE_ACK`; Alpaca paper by default with the
same double gate; T212 read client refuses non-GET), secret handling in the
console (presence only, single-line values, key-name validation), bundled
Python launcher (`-s`, fixed path next to the program, argv lists, no shell),
CI workflow permissions are declared.
