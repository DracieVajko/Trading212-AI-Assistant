"""Advisory 10-Q analysis prompt library.

Seven evidence-first prompts distilled from public investor education. They
are prompts only — no invented numbers, no price targets, no broker action.
Every prompt requires the model to name the filing section it used.
"""

from __future__ import annotations

from typing import Any

EVIDENCE_RULE = (
    "Use only the attached filing. Never invent a number. For every figure, "
    "name the filing section it came from. If a fact is not disclosed, say "
    "'not disclosed'. This is research, not investment advice."
)

PROMPTS: tuple[dict[str, str], ...] = (
    {
        "id": "1",
        "title": "WHERE DOES THE MONEY COME FROM?",
        "prompt": (
            "Read the attached 10-Q for [COMPANY]. Break revenue down by business. "
            "What share of the total is each, and which grew or shrank vs a year ago? "
            "Name the section each number came from."
        ),
        "data": "revenue segments",
    },
    {
        "id": "2",
        "title": "DID THEY CHANGE WHAT THEY PROMISED?",
        "prompt": (
            "Compare the outlook, guidance and spending plans in this filing with "
            "the previous one. Quote both versions word for word and tell me what changed."
        ),
        "data": "guidance text, two filings",
    },
    {
        "id": "3",
        "title": "WHAT NEW RISKS DID THEY ADD?",
        "prompt": (
            "Diff the risk factors against the previous filing. Show only what's new. "
            "If this 10-Q adds none, compare Item 1A in the last two 10-Ks and count key words."
        ),
        "data": "risk factors, two filings",
    },
    {
        "id": "4",
        "title": "IS IT MAKING CASH OR BURNING IT?",
        "prompt": (
            "Take cash from operations minus spending on property and equipment, "
            "this year so far vs the same months last year. Where else did the cash go?"
        ),
        "data": "cash flow statement",
    },
    {
        "id": "5",
        "title": "ARE INSIDERS SELLING, AND WHY?",
        "prompt": (
            "List every insider Form 4 in the last 90 days. For each sale, give the "
            "transaction code and read the footnotes: was it planned, to pay tax, or a choice?"
        ),
        "data": "Form 4 filings",
    },
    {
        "id": "6",
        "title": "DOES ONE CUSTOMER MATTER TOO MUCH?",
        "prompt": (
            "Is any single customer over 10% of revenue or of money owed to the company? "
            "Has that changed since the last filing? Quote the sentence."
        ),
        "data": "customer concentration disclosure",
    },
    {
        "id": "7",
        "title": "WHAT CHANGED SINCE LAST QUARTER?",
        "prompt": (
            "Put this quarter next to the last one in a table. Only show the lines that "
            "moved, with both numbers and the change."
        ),
        "data": "two quarterly income statements",
    },
)

for _item in PROMPTS:
    _item["prompt"] = _item["prompt"] + " " + EVIDENCE_RULE


def build_prompt(prompt_id: str, company: str = "[COMPANY]") -> str:
    item = next((p for p in PROMPTS if p["id"] == str(prompt_id)), None)
    if item is None:
        raise ValueError(f"unknown filing prompt id: {prompt_id}")
    return item["prompt"].replace("[COMPANY]", str(company))


def render_markdown(company: str = "[COMPANY]") -> str:
    lines = [f"# 10-Q analysis prompts — {company}", "",
             "Advisory research only. No price targets, no orders.", ""]
    for item in PROMPTS:
        lines.extend([
            f"## {item['id']}. {item['title']}",
            "",
            build_prompt(item["id"], company),
            "",
            f"Data needed: {item['data']}",
            "",
        ])
    return "\n".join(lines)
