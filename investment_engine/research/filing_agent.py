"""Advisory LLM processing of SEC filing prompts.

Uses the existing provider chain; never fine-tunes and never places orders.
Fail-open: a failed prompt is recorded as unavailable and the run continues.
"""

from __future__ import annotations

import json
from typing import Any

from investment_engine.research import filing_prompts

MAX_EVIDENCE_CHARS = 6000
DISCLAIMER = "Advisory research only. No price targets, no orders, no guaranteed returns."


def run_filing_agent(
    filing_result: dict[str, Any],
    provider: Any,
    settings: Any = None,
    *,
    prompt_ids: list[str] | None = None,
    tokens: int = 700,
) -> dict[str, Any]:
    """Run the selected filing prompts through the existing provider."""
    from investment_engine.providers.generation import generate_with_fallback

    ids = [str(i) for i in (prompt_ids or filing_result.get("prompt_ids") or [])]
    prompts = list(filing_result.get("prompts") or [])
    evidence = filing_result.get("evidence") or {}
    evidence_text = json.dumps(evidence, ensure_ascii=False, default=str)[:MAX_EVIDENCE_CHARS]

    out: dict[str, Any] = {
        "ticker": str(filing_result.get("ticker") or "?"),
        "cik": filing_result.get("cik"),
        "answers": [],
        "unavailable": [],
        "disclaimer": DISCLAIMER,
    }
    for index, (prompt_id, prompt) in enumerate(zip(ids, prompts)):
        if prompt_ids and prompt_id not in {str(i) for i in prompt_ids}:
            continue
        full_prompt = (
            f"{prompt}\n\n"
            f"DETERMINISTIC EVIDENCE EXCERPTS (may be incomplete):\n{evidence_text}\n\n"
            f"{filing_prompts.EVIDENCE_RULE}\n"
            "Return concise Markdown. If the evidence does not answer the question, "
            "say 'not disclosed'. Never give a price target."
        )
        item: dict[str, Any] = {
            "prompt_id": prompt_id,
            "title": filing_prompts.PROMPTS[index]["title"]
            if index < len(filing_prompts.PROMPTS) else prompt_id,
            "status": "OK",
        }
        try:
            answer = generate_with_fallback(
                provider, full_prompt, settings, tokens=tokens, stage="filing"
            )
            item["answer"] = str(answer or "").strip()
        except Exception as exc:
            item["status"] = "UNAVAILABLE"
            item["answer"] = ""
            out["unavailable"].append(f"{prompt_id}: {type(exc).__name__}")
        out["answers"].append(item)
    return out


def render_markdown(result: dict[str, Any]) -> str:
    lines = [
        f"# Filing analysis — {result.get('ticker', '?')} (advisory)",
        "",
        result.get("disclaimer", DISCLAIMER),
        "",
    ]
    for item in result.get("answers") or []:
        lines.extend([
            f"## {item.get('prompt_id')}. {item.get('title', '')}",
            "",
            item.get("answer") or "_unavailable_",
            "",
        ])
    if result.get("unavailable"):
        lines.extend(["## Unavailable prompts", ""])
        lines.extend(f"- {u}" for u in result["unavailable"])
        lines.append("")
    return "\n".join(lines)
