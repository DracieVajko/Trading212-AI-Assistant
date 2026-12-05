"""Broker adapter contract shared by T212, manual imports and future brokers.

Advisory read paths are always available. Order methods must raise
``BrokerOrderError`` when the adapter does not support orders (e.g. manual).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Protocol


class BrokerOrderError(RuntimeError):
    """Raised when an adapter cannot place orders or the broker rejects one."""


class BrokerConfigError(RuntimeError):
    """Raised when an adapter is missing credentials or configuration."""


@dataclass
class Holding:
    symbol: str
    quantity: float = 0.0
    average_price: float | None = None
    currency: str = "EUR"
    market_value_eur: float | None = None
    name: str = ""
    group: str = ""


@dataclass
class BrokerSummary:
    broker: str
    environment: str = "manual"
    total_equity_eur: float = 0.0
    cash_eur: float = 0.0
    positions: list[Holding] = field(default_factory=list)
    notes: list[str] = field(default_factory=list)


class BrokerAdapter(Protocol):
    """Minimal broker surface used by the general assistant and reports.

    ``verification`` records how far the adapter has been validated:
    ``in-use`` (running in production), ``paper-verified`` (checked against a
    broker sandbox) or ``unverified`` (built from vendor docs + unit tests).
    """

    name: str
    supports_orders: bool
    verification: str

    def account_summary(self) -> BrokerSummary: ...

    def positions(self) -> list[Holding]: ...

    def order_history(self, limit: int = 100) -> list[dict[str, Any]]: ...

    def place_market_order(self, symbol: str, quantity: float, **kwargs: Any) -> dict[str, Any]: ...

    def place_bracket(
        self, symbol: str, quantity: float, stop: float, target: float, **kwargs: Any
    ) -> dict[str, Any]: ...

    def cancel(self, order_id: str) -> bool: ...
