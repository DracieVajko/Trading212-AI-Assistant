"""Broker selection by name: one adapter surface, several back ends."""

from __future__ import annotations

from typing import Any

from investment_engine.brokers.base import BrokerConfigError
from investment_engine.brokers.manual import ManualBrokerAdapter

BROKERS: dict[str, str] = {
    "manual": "CSV/JSON/XLSX holdings export; read-only, no orders",
    "alpaca": "Alpaca Trading API v2; paper by default, live orders gated",
    "ibkr": "Interactive Brokers Client Portal Web API via the local gateway",
    "saxo": "Saxo Bank OpenAPI; simulation by default, live orders gated",
    "t212": "Trading 212 via the existing portfolio_ai_assistant.py entry point",
}

# How far each adapter has actually been validated. "unverified" means it was
# built from vendor documentation plus mocked unit tests, not a live account.
BROKER_STATUS: dict[str, str] = {
    "manual": "in-use",
    "alpaca": "unverified",
    "ibkr": "unverified",
    "saxo": "unverified",
    "t212": "in-use",
}


def get_broker(name: str, **kwargs: Any):
    """Return a broker adapter instance for ``name``.

    ``t212`` is intentionally not wrapped here: it already has a full pipeline
    with reconciliation and live gates in ``portfolio_ai_assistant.py``.
    """
    key = str(name or "").strip().lower()
    if key in ("manual", "file", "csv", "excel"):
        return ManualBrokerAdapter(**kwargs)
    if key == "alpaca":
        from investment_engine.brokers.alpaca import AlpacaBrokerAdapter

        return AlpacaBrokerAdapter(**kwargs)
    if key == "ibkr":
        from investment_engine.brokers.ibkr import IBKRBrokerAdapter

        return IBKRBrokerAdapter(**kwargs)
    if key == "saxo":
        from investment_engine.brokers.saxo import SaxoBrokerAdapter

        return SaxoBrokerAdapter(**kwargs)
    if key == "t212":
        raise BrokerConfigError(
            "T212 is served by portfolio_ai_assistant.py; "
            "this registry covers manual, Alpaca, IBKR and Saxo"
        )
    raise BrokerConfigError(f"unknown broker: {name!r}")
