# Security Audit Report

Date: 2026-12-15/16 · Workspace: `D:\AI\Projekty\PortfolioAI_Assistant`
Auditor: agent-assisted (Senior AppSec review) · Branch: `main` (working tree had the session's uncommitted changes; nothing was committed or pushed by this audit)

## A. Executive Summary

The workspace is a local-first Python trading assistant (CLI, no web server) with a
Rust desktop console and one GitHub Actions workflow. Overall posture is good:

- No hardcoded credentials in tracked source or git history.
- No SQL injection, command injection, unsafe deserialization or `eval`/`exec`
  of untrusted data found in manual review; semgrep (117 security rules) is clean.
- LLM output is never executed - it is parsed as JSON and validated with pydantic.
- Broker writes are layered (read-only client refuses non-GET; guarded order layer
  with ledger, caps and kill switch).
- All direct Python dependencies and the Rust lockfile currently have **no known
  vulnerable versions** (OSV API, cargo-audit).

One real credential exposure was found: a **Gemini API key leaked into two local,
gitignored artifact files** on 2026-11-14 (log + run events), from a requests
exception that embedded the key-bearing URL. The provider code has since been fixed
(redaction + regression test); the exposed key still **needs rotation** by the owner.

One hardening fix was implemented: GitHub Actions are now pinned to immutable
commit SHAs instead of floating tags.

## B. Scan Coverage

| Tool | Version | Scope | Result |
|---|---|---|---|
| gitleaks | 8.30.1 | working tree (1.96 GB incl. logs/reports/data) | 127 hits - all 8-char placeholder values (`REDACTED`), 1 line additionally contains a real Google key (F-01) |
| gitleaks | 8.30.1 | git history (248 commits) | 6 hits - all placeholders / variable names, no real secret |
| semgrep | 1.189.0 | `p/security-audit` + `p/secrets`, 117 rules, 462 tracked files | 0 findings |
| cargo-audit | (RustSec DB, 2026) | `desktop/portfolio-console/Cargo.lock` | 0 vulnerabilities; 5 unmaintained crates; 1 yanked crate |
| OSV API | osv.dev | 21 direct Python deps at installed versions | 0 vulnerable packages |
| pip-audit | latest | installed site-packages (all transitive deps), OSV service | 0 known vulnerabilities (exit 0) |
| pytest | baseline | full offline suite | 1563 passed, 2 skipped |

Manual review covered: subprocess/shell use, SQL construction, zip extraction,
path handling, HTML rendering, secret handling/redaction, LLM trust boundary,
broker auth layer, CI workflow and agent permission configuration.

Not available / not applicable: trivy, osv-scanner CLI, nuclei, bandit,
Shannon, Strix. Nuclei/Shannon/Strix also require a running web target and
explicit approval - this project is a local CLI with no web server, so dynamic
web scanning was out of scope. No Docker/Kubernetes/Terraform files exist.

## C. Findings Summary

| Severity | Initial | Fixed | Remaining |
|---|---|---|---|
| Critical | 0 | 0 | 0 |
| High | 1 | 0 (code fixed earlier; key rotation is an owner action) | 1 |
| Medium | 0 | 0 | 0 |
| Low | 0 | 0 | 0 |
| Informational | 6 | 1 (CI pinning) | 5 |

## D. Detailed Findings

### F-01 - Gemini API key leaked into local log artifacts (HIGH, confirmed)
- **Files:** `logs/demo/portfolio_2026-11-14_14-30-39.log:116`, `reports/run_events.jsonl:7001`
- **Root cause:** a `requests` exception message embedded the full URL `...generateContent?key=<39-char AIza key>`; the exception text was logged.
- **Evidence:** both lines contain `key=` followed by a 39-character value starting `AIza` (value never printed here). Both files are gitignored; gitleaks history shows the key was never committed.
- **Current code:** `investment_engine/providers/gemini.py` now redacts `key=...` in error text and `tests/test_providers_new.py::test_gemini_error_never_leaks_the_key` guards it.
- **Remediation (owner):** rotate/revoke the Gemini key at Google AI Studio; optionally delete the two old artifacts (they are local, generated files).

### F-02 - `shell=True` in the watchdog scheduler (LOW, by design)
- **File:** `scripts/watchdog.py:224`
- **Analysis:** the command comes from `watchdog.json`, a local trusted config; the module documents that it must never be populated from untrusted input. Anyone able to edit it already has code execution on the machine.
- **Recommendation:** keep as is; never expose watchdog config to remote input.

### F-03 - GitHub Actions referenced by floating tags (INFORMATIONAL, fixed)
- **File:** `.github/workflows/ci.yml`
- **Fix applied:** `actions/checkout@v5` and `actions/setup-python@v6` pinned to commit SHAs (`fbc6f39…`, `ece7cb0…`) with version comments. Workflow permissions were already least-privilege (`contents: read`).

### F-04 - Zip import relies on stdlib traversal protection (INFORMATIONAL)
- **Files:** `investment_engine/product/training_pack.py:250`, `contributions.py:138`
- **Analysis:** `ZipFile.extractall` in Python 3.12 strips absolute paths and `..` components and does not create symlinks, so classic zip-slip is not exploitable. Extracted content is then parsed as JSON only.
- **Recommendation:** optional defense-in-depth member-name validation before extraction.

### F-05 - Unmaintained Rust crates in the desktop console (INFORMATIONAL)
- `chrono`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive` are flagged unmaintained; `owned_ttf_parser` is yanked. No advisories with fixes exist. They are GUI-only dependencies of a local desktop app; monitor for replacements.

### F-06 - LLM prompt-injection surface (INFORMATIONAL)
- Untrusted news/web text reaches LLM prompts. Impact is bounded: LLM output is schema-validated and never executed; trade execution is deterministic (guard, caps, ledger, kill switch) and does not act on free-form model text. Keep it that way.

### F-07 - Secrets handling (INFORMATIONAL - positive finding)
- `api.env` resolution (project default, user override, `PORTFOLIO_SECRETS_FILE`), gitignore coverage and `opencode.json` read/edit denies for `*.env` were verified. `verify_environment.py` checks that no secret file is tracked.

### F-08 - Agent/tool configuration (INFORMATIONAL - positive finding)
- `opencode.json` denies shell/grep/glob/read access to secret names and files; MCP servers are local trusted binaries. No over-broad permissions beyond those pattern denies (which are blunt by design).

## E. Changes Implemented

- `.github/workflows/ci.yml`: pinned `actions/checkout` and `actions/setup-python` to immutable SHAs (F-03).
- No other code changes: no other finding justified one (all other hits were placeholders or by-design behavior).

## F. Remaining Risks

- F-01 exposed Gemini key until rotated - **owner action required**.
- Full transitive Python dependency audit (pip-audit resolution) not completed on this network; direct dependencies are clean per OSV.
- Rust unmaintained crates (F-05) - no fix available today.
- Dynamic web testing was not applicable; no runtime exploit validation was performed.

## G. Verification

- `pytest tests/ -q` → **1563 passed, 2 skipped** (baseline, before changes).
- `semgrep scan --config p/security-audit --config p/secrets` → 0 findings (462 files, 117 rules).
- `semgrep` on the edited workflow → 0 findings.
- `gitleaks dir` / `gitleaks git` → only placeholder hits plus F-01 (documented).
- `cargo audit --file desktop/portfolio-console/Cargo.lock --json` → vulnerabilities: 0.
- OSV API queries for 21 direct Python packages → no vulnerable versions.
- `pip-audit --path <user site-packages> --vulnerability-service osv` → **No known vulnerabilities found (exit 0)**. The `-r requirements.txt` resolution mode hung on this network and was abandoned; auditing the installed environment covers the same packages transitively.

## H. Recommendations

1. Rotate the Gemini key and purge the two old artifacts (F-01).
2. Optional: validate zip member names on import (F-04).
3. Keep LLM output non-executable and continue validating it against schemas.
4. Track replacements for the unmaintained Rust GUI dependencies when upstream offers them.

## Re-verification 2026-12-25 (overnight maintenance run)

Scope: `D:\AI\Plugins\PortfolioAI\pc-app` (branch `main`, HEAD `ccfedae` at start, clean tree).
Static scanners only - no active exploitation; `PUSH=no` (local commit only).

| Tool | Command | Result |
|---|---|---|
| Gitleaks | git history (6 hits) + working tree | History: only placeholder/env-var names (`UNSLOTH_API_KEY`, `TRADING212_API_KEY`, `cache_key=`), no real secret. Working tree: placeholders/build artifacts plus the known **F-01** old gitignored `logs/demo/portfolio_2026-11-14_14-30-39.log:116` (Gemini key) - **rotation by owner still pending**; history and tracked sources stay clean. |
| Semgrep | `--config p/security-audit --config p/secrets`, excluding `target`, `logs`, `reports`, `data`, `runtime`, `history`, `vendor`, `OUTPUTExample`, `training_pack`, `tests`, caches | 0 findings. |
| OSV-Scanner | v2.7.1 `scan source --lockfile requirements.txt --lockfile requirements-dev.txt --lockfile desktop/portfolio-console/Cargo.lock` | `Cargo.lock`: 5 informational unmaintained advisories - `chrono 0.4.45` (RUSTSEC-2026-0543), `ttf-parser 0.25.1` (RUSTSEC-2026-0192), `zbus_names 4.3.5` (RUSTSEC-2026-0371), `zvariant 5.15.1` (RUSTSEC-2026-0370), `zvariant_derive 5.15.1` (RUSTSEC-2026-0372). `requirements.txt`: `pillow 13.0.0` GHSA-rr9w-vmjp-9cg9 (ImageMath integer div/mod hardware exception on a crafted mode-`I` TIFF; **no fixed release exists yet**, app does not use `ImageMath`). `requirements-dev.txt` hits (`certifi 2026.7.22`, `idna 3.9.0`, `pip 9.0.3`) are minimum-version resolutions of dev-tool transitive deps, not installed versions: `certifi>=2026.10.23` floor, installed `certifi 2026.11.20`, `idna 3.22`, `pip 26.3.1`. |
| pip-audit | `python -m pip_audit --vulnerability-service osv` (installed env) | 1 finding: `pillow 13.0.0` CVE-2026-137940 (same ImageMath advisory, no fix available). |
| Trivy | `fs --scanners vuln,secret,misconfig` run from repo root, skipping `desktop/portfolio-console/target`, `logs`, `reports`, `data`, `runtime`, `history`, `vendor`, `OUTPUTExample`, `training_pack`, `tests`, caches | 0 vulnerabilities (`Cargo.lock`, `requirements.txt`), no secrets, no misconfigurations in the scanned source tree. |
| Pytest | `python -m pytest tests/ -q` | 1626 passed, 2 skipped. |
| Console tests | `cargo test --workspace --offline`, `cargo fmt --all -- --check` | 10 + 79 passed; fmt clean. Clippy unavailable on this host (clippy 0.1.100 vs rustc 1.99.1, E0514 toolchain mismatch). |
| Desloppify | `desloppify scan --path . --no-badge` (fresh state) | Objective 88.2/100; strict 22.0 only because the 20 subjective dimensions are unscored (initial review not run). 1041 open objective issues; health: code quality 85.5%, security 96.1%, file health 85.1%, duplication 97.2%, test health 80.2%. Security detector hits are `log_sensitive` on CLI status output that prints key names / `set` / `missing` only (verified, no values) - false positives. |

### Manual review of code added since the previous audit

- `scripts/startup.py`: powershell is invoked with an argument list (no shell string), Linux
  `.desktop` / macOS plist values are escaped, `remove_entry` only unlinks the fixed per-user
  entry path.
- `console-core/src/autostart.rs`: `ps_quote` doubles single quotes and `shell_quote` escapes
  quotes before building PowerShell/shell commands; paths come from the repo canonical path.
- `console-app/src/app.rs`: tools/watchdog are spawned with hardcoded argv arrays (no shell
  interpolation, `CREATE_NO_WINDOW` on Windows).
- `console-core/src/secrets.rs`: status never exposes values; `update()` now rejects keys
  containing `=`, CR/LF and values containing CR/LF (prevents forging extra dotenv entries
  through a pasted value), with regression test `update_rejects_multiline_values_and_bad_keys`.
  Values are written via temp file + rename with `0600` on POSIX.

### Fixed in this run

- `secrets::update()` input hardening + regression test (see above). No other code changes.

### Not tested / remaining

- F-01 (old Gemini key in gitignored `logs/demo/...` + `reports/run_events.jsonl`) still
  requires owner rotation and deletion of the old artifacts.
- `pillow` GHSA-rr9w-vmjp-9cg9: no upstream fix; revisit when a release appears.
- macOS/Linux startup entries and console tray/autostart are unit-tested/type-checked only on
  this Windows host; the running tray instance was left untouched and the GUI was not
  re-rendered headlessly.
- Clippy could not run on this host (toolchain mismatch); desloppify subjective review was not
  attempted (needs the batch review runner).

## Re-check 2026-12-26 (version 0.2.0)

| Tool | Scope | Result |
|---|---|---|
| Gitleaks | working folder; all 286 commits | no leaks; 6 matches in history, all are setting names (for example the name of a key variable), not values |
| Semgrep (python, security-audit, github-actions) | 311 files | 0 findings |
| Trivy | requirements, Cargo.lock, secrets, configuration | 0 findings |
| OSV-Scanner | requirements.txt, Cargo.lock | no fixable vulnerability; Pillow GHSA-rr9w-vmjp-9cg9 (medium, no fix yet, needs a crafted image and ImageMath, which this project does not use on foreign images); 5 crates marked unmaintained (chrono, ttf-parser, zbus/zvariant) |

New in this version: the app updater (HTTPS only, GitHub release of this
repository only, SHA-256 check, unsafe paths and links refused; releases are not
signed) and forced-off live order flags for commands started by a button.

Privacy note: pictures committed before 0.2.0 showed real portfolio values. They
were replaced with invented data, but older commits still contain them.
