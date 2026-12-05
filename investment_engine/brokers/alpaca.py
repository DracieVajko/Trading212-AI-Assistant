"""Alpaca broker adapter (Trading API v2, paper by default).

Plain REST over ``requests`` — no vendor SDK, no hidden state.

Credentials come from the environment, normally loaded from the secrets file
by ``investment_engine.secrets.load_secrets()``. They are never logged, never
written to disk and never included in error messages.

Environment:
  ALPACA_API_KEY_ID / ALPACA_API_SECRET_KEY   credentials (required)
  ALPACA_PAPER=0                              switch to the live host
  ALPACA_LIVE_ORDER_ENABLED=1                 live order kill switch
  ALPACA_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING   live order acknowledgement

Paper orders are simulated by Alpaca and allowed. Live orders need both
switches, mirroring the T212 live gate.
"""

from __future__ import annotations

import os
from typing import Any

from investment_engine.brokers.base import (
    BrokerConfigError,
    BrokerOrderError,
    BrokerSummary,
    Holding,
)

PAPER_HOST = "https://paper-api.alpaca.markets"
LIVE_HOST = "https://api.alpaca.markets"
LIVE_ACK = "I_UNDERSTAND_LIVE_TRADING"

# Static fallback anchors; a live FX lookup can be injected instead.
_STATIC_FX_TO_EUR = {
    "EUR": 1.0,
    "USD": 0.922,
    "GBP": 1.183,
    "CHF": 1.04,
    "CAD": 0.67,
    "AUD": 0.60,
    "JPY": 0.0062,
    "HKD": 0.118,
    "SGD": 0.69,
    "NOK": 0.086,
    "SEK": 0.087,
    "DKK": 0.134,
    "PLN": 0.23,
    "CZK": 0.040,
}


class AlpacaBrokerAdapter:
    """Read/write adapter for Alpaca; paper trading by default."""

    name = "alpaca"
    supports_orders = True
    verification = "unverified"

    def __init__(
        self,
        *,
        api_key: str | None = None,
        api_secret: str | None = None,
        paper: bool | None = None,
        fx_to_eur: dict[str, float] | None = None,
        timeout: float = 15.0,
        session: Any | None = None,
    ) -> None:
        self._key = api_key if api_key is not None else os.getenv("ALPACA_API_KEY_ID", "")
        self._secret = (
            api_secret if api_secret is not None else os.getenv("ALPACA_API_SECRET_KEY", "")
        )
        if paper is None:
            paper = os.getenv("ALPACA_PAPER", "1").strip() not in ("0", "false", "False", "no")
        self.paper = bool(paper)
        self._fx = dict(fx_to_eur) if fx_to_eur else dict(_STATIC_FX_TO_EUR)
        self._timeout = float(timeout)
        self._session = session
        self.last_rate_limit: dict[str, str] = {}

    # ------------------------------------------------------------------ config
    @property
    def environment(self) -> str:
        return "paper" if self.paper else "live"

    @property
    def base_url(self) -> str:
        return PAPER_HOST if self.paper else LIVE_HOST

    def _headers(self) -> dict[str, str]:
        if not self._key or not self._secret:
            raise BrokerConfigError(
                "alpaca credentials missing: set ALPACA_API_KEY_ID and "
                "ALPACA_API_SECRET_KEY (normally in the secrets file)"
            )
        return {
            "APCA-API-KEY-ID": self._key,
            "APCA-API-SECRET-KEY": self._secret,
            "Accept": "application/json",
        }

    def configured(self) -> bool:
        """True when both credentials are present. Never returns the values."""
        return bool(self._key and self._secret)

    # ------------------------------------------------------------------- http
    def _request(
        self,
        method: str,
        path: str,
        *,
        params: dict[str, Any] | None = None,
        json_body: dict[str, Any] | None = None,
    ) -> Any:
        import requests

        if self._session is None:
            self._session = requests.Session()
        headers = self._headers()  # config errors must surface, not be wrapped
        url = f"{self.base_url}{path}"
        try:
            response = self._session.request(
                method,
                url,
                headers=headers,
                params=params,
                json=json_body,
                timeout=self._timeout,
            )
        except Exception as exc:  # network failure: never echo headers
            raise BrokerOrderError(
                f"alpaca request failed: {type(exc).__name__}"
            ) from None

        self.last_rate_limit = {
            key: value
            for key, value in response.headers.items()
            if key.lower().startswith("x-ratelimit")
        }
        if response.status_code >= 400:
            message = ""
            try:
                payload = response.json()
                if isinstance(payload, dict):
                    message = str(payload.get("message") or payload.get("error") or "")
            except Exception:
                message = ""
            raise BrokerOrderError(
                f"alpaca HTTP {response.status_code}: {message[:200] or 'request rejected'}"
            )
        if response.status_code == 204 or not response.content:
            return None
        return response.json()

    # ------------------------------------------------------------------- read
    def _fx_rate(self, currency: str) -> tuple[float, str]:
        code = str(currency or "USD").strip().upper()
        if code == "EUR":
            return 1.0, "EUR"
        rate = self._fx.get(code)
        if rate and rate > 0:
            return float(rate), "static-fallback"
        return 1.0, "unresolved-native"

    def account_summary(self) -> BrokerSummary:
        account = self._request("GET", "/v2/account") or {}
        currency = str(account.get("currency") or "USD").upper()
        rate, source = self._fx_rate(currency)
        positions = self.positions()
        equity = float(account.get("equity") or 0.0)
        cash = float(account.get("cash") or 0.0)
        notes = [
            f"native currency {currency}",
            f"account status {account.get('status') or 'unknown'}",
            f"fx {currency}->EUR {rate:.4f} ({source})",
        ]
        if source == "unresolved-native":
            notes.append("WARNING: values are native, not converted to EUR")
        return BrokerSummary(
            broker=self.name,
            environment=self.environment,
            total_equity_eur=round(equity * rate, 2),
            cash_eur=round(cash * rate, 2),
            positions=positions,
            notes=notes,
        )

    def positions(self) -> list[Holding]:
        rows = self._request("GET", "/v2/positions") or []
        holdings: list[Holding] = []
        for row in rows if isinstance(rows, list) else []:
            if not isinstance(row, dict):
                continue
            currency = str(row.get("currency") or "USD").upper()
            rate, _ = self._fx_rate(currency)
            try:
                quantity = float(row.get("qty") or 0.0)
                avg = float(row.get("avg_entry_price") or 0.0)
                value = float(row.get("market_value") or 0.0)
            except (TypeError, ValueError):
                continue
            holdings.append(
                Holding(
                    symbol=str(row.get("symbol") or "").upper(),
                    quantity=quantity,
                    average_price=avg or None,
                    currency=currency,
                    market_value_eur=round(value * rate, 2),
                    name=str(row.get("symbol") or ""),
                    group="alpaca",
                )
            )
        return holdings

    def order_history(self, limit: int = 100) -> list[dict[str, Any]]:
        rows = self._request(
            "GET",
            "/v2/orders",
            params={"status": "all", "limit": max(1, min(int(limit), 500)), "direction": "desc"},
        ) or []
        out: list[dict[str, Any]] = []
        for row in rows if isinstance(rows, list) else []:
            if not isinstance(row, dict):
                continue
            out.append(
                {
                    "id": row.get("id"),
                    "symbol": str(row.get("symbol") or "").upper(),
                    "side": row.get("side"),
                    "quantity": row.get("qty"),
                    "filled_quantity": row.get("filled_qty"),
                    "type": row.get("type"),
                    "status": row.get("status"),
                    "submitted_at": row.get("submitted_at"),
                    "filled_avg_price": row.get("filled_avg_price"),
                }
            )
        return out

    def market_clock(self) -> dict[str, Any]:
        clock = self._request("GET", "/v2/clock") or {}
        return {
            "is_open": bool(clock.get("is_open")),
            "next_open": clock.get("next_open"),
            "next_close": clock.get("next_close"),
            "timestamp": clock.get("timestamp"),
        }

    # ------------------------------------------------------------------ write
    def _ensure_orders_allowed(self) -> None:
        if not self.configured():
            raise BrokerConfigError("alpaca credentials missing; cannot place orders")
        if self.paper:
            return
        if os.getenv("ALPACA_LIVE_ORDER_ENABLED", "").strip() != "1":
            raise BrokerOrderError(
                "live orders disabled: set ALPACA_LIVE_ORDER_ENABLED=1"
            )
        if os.getenv("ALPACA_LIVE_ACK", "").strip() != LIVE_ACK:
            raise BrokerOrderError(
                f"live orders disabled: set ALPACA_LIVE_ACK={LIVE_ACK}"
            )

    @staticmethod
    def _side(value: Any, default: str = "buy") -> str:
        side = str(value or default).strip().lower()
        if side not in ("buy", "sell"):
            raise BrokerOrderError(f"invalid side: {value!r} (buy or sell)")
        return side

    @staticmethod
    def _qty(value: Any) -> float:
        try:
            quantity = float(value)
        except (TypeError, ValueError):
            raise BrokerOrderError(f"invalid quantity: {value!r}") from None
        if quantity <= 0:
            raise BrokerOrderError("quantity must be positive")
        return quantity

    def place_market_order(
        self, symbol: str, quantity: float, **kwargs: Any
    ) -> dict[str, Any]:
        self._ensure_orders_allowed()
        ticker = str(symbol or "").strip().upper()
        if not ticker:
            raise BrokerOrderError("symbol is required")
        body = {
            "symbol": ticker,
            "qty": str(self._qty(quantity)),
            "side": self._side(kwargs.get("side")),
            "type": "market",
            "time_in_force": str(kwargs.get("time_in_force") or "day"),
        }
        return self._request("POST", "/v2/orders", json_body=body) or {}

    def place_bracket(
        self, symbol: str, quantity: float, stop: float, target: float, **kwargs: Any
    ) -> dict[str, Any]:
        self._ensure_orders_allowed()
        ticker = str(symbol or "").strip().upper()
        if not ticker:
            raise BrokerOrderError("symbol is required")
        try:
            stop_price = float(stop)
            target_price = float(target)
        except (TypeError, ValueError):
            raise BrokerOrderError("stop and target must be numbers") from None
        if stop_price <= 0 or target_price <= 0:
            raise BrokerOrderError("stop and target must be positive")
        body = {
            "symbol": ticker,
            "qty": str(self._qty(quantity)),
            "side": self._side(kwargs.get("side")),
            "type": "market",
            "time_in_force": str(kwargs.get("time_in_force") or "gtc"),
            "order_class": "bracket",
            "take_profit": {"limit_price": f"{target_price:.4f}"},
            "stop_loss": {"stop_price": f"{stop_price:.4f}"},
        }
        return self._request("POST", "/v2/orders", json_body=body) or {}

    def cancel(self, order_id: str) -> bool:
        self._ensure_orders_allowed()
        if not str(order_id or "").strip():
            raise BrokerOrderError("order id is required")
        self._request("DELETE", f"/v2/orders/{order_id}")
        return True
