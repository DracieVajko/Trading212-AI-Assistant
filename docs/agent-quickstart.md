# Agent quickstart

1. Download Portfolio AI (or clone this repo).
2. Tell your agent (Claude Code, Claude Desktop, OpenCode, Codex, Cursor, …):
   *"Set up Portfolio AI."*

The agent then runs, in order:

| Step | Command | What happens |
|---|---|---|
| Check | `console-cli agent doctor` | JSON with `problems[]`; each has a `fix` command |
| Install | `console-cli agent setup --profile recommended --yes` | copies missing example configs (never overwrites), installs Python packages, creates agent files, runs doctor again |
| Keys | `console-cli agent providers set openrouter --ask` | a small window asks **you** for the key; the agent never sees it |
| Connect | `console-cli agent integrate all --write` | adds the `portfolio-ai` MCP server to every installed harness, with a backup of each file |

Restart the harness. Then ask, for example: *"Show my watchlist"*, *"Add MSFT and
run a full report"*, *"What did the last digest say?"*.

Profiles: `minimal` (configs only), `recommended` (+ Python packages, agent
files), `full` (+ offline environment check). Without `--yes`, setup only shows
the plan.

Undo the harness entries with `console-cli agent integrate all --write --remove`.

The agent can never place trades. Broker reads need you to start the server
with `PORTFOLIO_AGENT_BROKER_ENABLED=1`, and the agent must pass `confirm: true`.
