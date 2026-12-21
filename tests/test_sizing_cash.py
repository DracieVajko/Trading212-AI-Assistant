"""Shared ticket sizing must not starve a branch with more cash.

The plan is sized once for both branches and scaled down per branch at
execution, so sizing from a nearly empty live account blocked the demo
training branch too.
"""

from __future__ import annotations

import portfolio_ai_assistant as app


def test_sizing_cash_prefers_largest_account(monkeypatch):
    monkeypatch.setattr(app, "_account_cash_usd",
                        lambda: {"live": 0.37, "demo": 48745.77})
    assert app._sizing_cash_usd() == 48745.77


def test_sizing_cash_without_accounts(monkeypatch):
    monkeypatch.setattr(app, "_account_cash_usd", lambda: {})
    assert app._sizing_cash_usd() == 0.0
