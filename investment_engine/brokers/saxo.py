"""Saxo Bank OpenAPI adapter (simulation by default).

Bearer-token REST. Tokens come from the Saxo developer portal or an OAuth2
flow; this adapter does not implement token refresh, so a long-running process
must refresh them externally.

Environment:
  SAXO_ACCESS_TOKEN        bearer token (required)
  SAXO_PAPER=0             switch to the live gateway (default simulation)
  SAXO_ACCOUNT_KEY         account key (default: first from /port/v1/accounts/me)
  SAXO_LIVE_ORDER_ENABLED  live order kill switch
  SAXO_LIVE_ACK            must equal I_UNDERSTAND_LIVE_TRADING

Simulation host: https://gateway.saxobank.com/sim/openapi
Live host:       https://gateway.saxobank.com/openapi

Endpoints used (verified against Saxo reference docs, 2026-12-05):
  GET  /port/v1/accounts/me
  GET  /port/v1/balances/me
  GET  /port/v1/positions/me
  GET  /port/v1/orders/me
  GET  /ref/v1/instruments?Keywords=...
  POST /trade/v2/orders
  DELETE /trade/v2/orders/{OrderIds}?AccountKey=...

Bracket orders are not implemented: Saxo models them as related orders and
that flow needs a paper-verified design; the adapter refuses instead of
guessing.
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

SIM_HOST = "https://gateway.saxobank.com/sim/openapi"
LIVE_HOST = "https://gateway.saxobank.com/openapi"
LIVE_ACK = "I_UNDERSTAND_LIVE_TRADING"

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
}


class SaxoBrokerAdapter:
    """Read/write adapter for Saxo OpenAPI; simulation by default."""

    name = "saxo"
    supports_orders = True
    verification = "unverified"

    def __init__(
        self,
        *,
        access_token: str | None = None,
        account_key: str | None = None,
        paper: bool | None = None,
        timeout: float = 20.0,
        fx_to_eur: dict[str, float] | None = None,
        session: Any | None = None,
    ) -> None:
        self._token = (
            access_token
            if access_token is not None
            else os.getenv("SAXO_ACCESS_TOKEN", "")
        )
        self._account = account_key or os.getenv("SAXO_ACCOUNT_KEY") or ""
        if paper is None:
            paper = os.getenv("SAXO_PAPER", "1").strip() not in (
                "0",
                "false",
                "False",
                "no",
            )
        self.paper = bool(paper)
        self._timeout = float(timeout)
        self._fx = dict(fx_to_eur) if fx_to_eur else dict(_STATIC_FX_TO_EUR)
        self._session = session
        self._accounts_cache: list[dict[str, Any]] | None = None

    # ------------------------------------------------------------------ config
    @property
    def environment(self) -> str:
        return "paper" if self.paper else "live"

    @property
    def base_url(self) -> str:
        return SIM_HOST if self.paper else LIVE_HOST

    def configured(self) -> bool:
        return bool(self._token)

    def _headers(self) -> dict[str, str]:
        if not self._token:
            raise BrokerConfigError(
                "saxo token missing: set SAXO_ACCESS_TOKEN (developer portal or OAuth2)"
            )
        return {
            "Authorization": f"Bearer {self._token}",
            "Accept": "application/json",
        }

    # ------------------------------------------------------------------- http
    def _request(
        self,
        method: str,
        path: str,
        *,
        params: dict[str, Any] | None = None,
        json_body: Any = None,
    ) -> Any:
        import requests

        if self._session is None:
            self._session = requests.Session()
        headers = self._headers()  # config errors must surface unwrapped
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
        except Exception as exc:
            raise BrokerOrderError(
                f"saxo request failed: {type(exc).__name__}"
            ) from None
        if response.status_code >= 400:
            message = ""
            try:
                payload = response.json()
                if isinstance(payload, dict):
                    message = str(
                        payload.get("Message")
                        or payload.get("message")
                        or payload.get("ErrorCode")
                        or ""
                    )
            except Exception:
                message = ""
            raise BrokerOrderError(
                f"saxo HTTP {response.status_code}: {message[:200] or 'request rejected'}"
            )
        if response.status_code == 204 or not response.content:
            return None
        return response.json()

    # ------------------------------------------------------------------- read
    def _fx_rate(self, currency: str) -> tuple[float, str]:
        code = str(currency or "EUR").strip().upper()
        if code == "EUR":
            return 1.0, "EUR"
        rate = self._fx.get(code)
        if rate and rate > 0:
            return float(rate), "static-fallback"
        return 1.0, "unresolved-native"

    def accounts(self) -> list[dict[str, Any]]:
        if self._accounts_cache is None:
            payload = self._request("GET", "/port/v1/accounts/me") or {}
            rows = payload.get("Data") if isinstance(payload, dict) else payload
            self._accounts_cache = [r for r in (rows or []) if isinstance(r, dict)]
        return list(self._accounts_cache)

    def account_key(self) -> str:
        if self._account:
            return self._account
        for row in self.accounts():
            key = row.get("AccountKey") or row.get("AccountId")
            if key:
                self._account = str(key)
                return self._account
        raise BrokerConfigError(
            "saxo: no accounts for this token (check permissions and environment)"
        )

    def account_summary(self) -> BrokerSummary:
        balances = self._request("GET", "/port/v1/balances/me") or {}
        currency = str(balances.get("Currency") or "EUR").upper()
        rate, source = self._fx_rate(currency)
        positions = self.positions()
        notes = [f"native currency {currency}"]
        try:
            total = float(balances.get("TotalValue") or 0.0)
            cash = float(balances.get("CashBalance") or 0.0)
        except (TypeError, ValueError):
            total = cash = 0.0
            notes.append("balance fields unreadable")
        notes.append(f"fx {currency}->EUR {rate:.4f} ({source})")
        if source == "unresolved-native":
            notes.append("WARNING: values are native, not converted to EUR")
        return BrokerSummary(
            broker=self.name,
            environment=self.environment,
            total_equity_eur=round(total * rate, 2),
            cash_eur=round(cash * rate, 2),
            positions=positions,
            notes=notes,
        )

    def positions(self) -> list[Holding]:
        payload = self._request(
            "GET", "/port/v1/positions/me", params={"$top": 200}
        ) or {}
        rows = payload.get("Data") if isinstance(payload, dict) else payload
        holdings: list[Holding] = []
        for row in rows or []:
            if not isinstance(row, dict):
                continue
            base = row.get("PositionBase") or {}
            view = row.get("PositionView") or {}
            display = row.get("DisplayAndFormat") or {}

            def pick(*values: Any) -> Any:
                for value in values:
                    if value not in (None, ""):
                        return value
                return None

            symbol = str(
                pick(base.get("Symbol"), display.get("Symbol"), view.get("Symbol"))
                or ""
            ).upper()
            if not symbol:
                continue
            currency = str(
                pick(base.get("Currency"), display.get("Currency"), "EUR")
            ).upper()
            rate, _ = self._fx_rate(currency)
            try:
                quantity = float(pick(base.get("Amount"), view.get("Amount"), 0.0))
                average = float(
                    pick(view.get("AverageOpenPrice"), base.get("AverageOpenPrice"), 0.0)
                )
                value = float(
                    pick(
                        view.get("MarketValue"),
                        view.get("Exposure"),
                        base.get("MarketValue"),
                        0.0,
                    )
                )
            except (TypeError, ValueError):
                continue
            holdings.append(
                Holding(
                    symbol=symbol,
                    quantity=quantity,
                    average_price=average or None,
                    currency=currency,
                    market_value_eur=round(value * rate, 2),
                    name=str(pick(display.get("Description"), base.get("Description"), symbol)),
                    group=str(base.get("AssetType") or "saxo"),
                )
            )
        return holdings

    def order_history(self, limit: int = 100) -> list[dict[str, Any]]:
        payload = self._request(
            "GET", "/port/v1/orders/me", params={"$top": max(1, min(int(limit), 500))}
        ) or {}
        rows = payload.get("Data") if isinstance(payload, dict) else payload
        out: list[dict[str, Any]] = []
        for row in rows or []:
            if not isinstance(row, dict):
                continue
            view = row.get("OrderView") or {}
            display = row.get("DisplayAndFormat") or {}
            out.append(
                {
                    "id": row.get("OrderId"),
                    "symbol": str(display.get("Symbol") or row.get("Symbol") or "").upper(),
                    "side": view.get("BuySell") or row.get("BuySell"),
                    "quantity": view.get("Amount") or row.get("Amount"),
                    "filled_quantity": view.get("FilledAmount"),
                    "type": view.get("OrderType") or row.get("OrderType"),
                    "status": view.get("Status") or row.get("Status"),
                    "submitted_at": row.get("OrderTime") or view.get("OrderTime"),
                }
            )
        return out

    def search_instrument(
        self, symbol: str, asset_types: str = "Stock,Etf"
    ) -> dict[str, Any]:
        keyword = str(symbol or "").strip()
        if not keyword:
            raise BrokerOrderError("symbol is required")
        payload = self._request(
            "GET",
            "/ref/v1/instruments",
            params={"Keywords": keyword, "AssetTypes": asset_types, "$top": 10},
        ) or {}
        rows = payload.get("Data") if isinstance(payload, dict) else payload
        candidates = [r for r in (rows or []) if isinstance(r, dict)]
        if not candidates:
            raise BrokerOrderError(f"saxo: no instrument found for {keyword}")
        for row in candidates:
            if str(row.get("Symbol") or "").upper() == keyword.upper():
                return row
        return candidates[0]

    # ------------------------------------------------------------------ write
    def _ensure_orders_allowed(self) -> None:
        if not self.configured():
            raise BrokerConfigError("saxo token missing; cannot place orders")
        if self.paper:
            return
        if os.getenv("SAXO_LIVE_ORDER_ENABLED", "").strip() != "1":
            raise BrokerOrderError(
                "live Saxo orders disabled: set SAXO_LIVE_ORDER_ENABLED=1"
            )
        if os.getenv("SAXO_LIVE_ACK", "").strip() != LIVE_ACK:
            raise BrokerOrderError(
                f"live Saxo orders disabled: set SAXO_LIVE_ACK={LIVE_ACK}"
            )

    def place_market_order(
        self, symbol: str, quantity: float, **kwargs: Any
    ) -> dict[str, Any]:
        self._ensure_orders_allowed()
        side = str(kwargs.get("side") or "buy").strip().lower()
        if side not in ("buy", "sell"):
            raise BrokerOrderError(f"invalid side: {side!r} (buy or sell)")
        try:
            amount = float(quantity)
        except (TypeError, ValueError):
            raise BrokerOrderError(f"invalid quantity: {quantity!r}") from None
        if amount <= 0:
            raise BrokerOrderError("quantity must be positive")

        instrument = self.search_instrument(symbol)
        try:
            uic = int(instrument.get("Identifier") or instrument.get("Uic") or 0)
        except (TypeError, ValueError):
            uic = 0
        if uic <= 0:
            raise BrokerOrderError("saxo: instrument has no numeric identifier")
        asset_type = str(instrument.get("AssetType") or "Stock")

        body = {
            "AccountKey": self.account_key(),
            "Uic": uic,
            "AssetType": asset_type,
            "BuySell": "Buy" if side == "buy" else "Sell",
            "Amount": amount,
            "OrderType": "Market",
            "OrderDuration": {"DurationType": "DayOrder"},
            "ManualOrder": False,
        }
        result = self._request("POST", "/trade/v2/orders", json_body=body) or {}
        info = result.get("ErrorInfo") if isinstance(result, dict) else None
        if info:
            raise BrokerOrderError(f"saxo order rejected: {str(info)[:200]}")
        return result

    def place_bracket(
        self, symbol: str, quantity: float, stop: float, target: float, **kwargs: Any
    ) -> dict[str, Any]:
        raise BrokerOrderError(
            "saxo: bracket orders need the related-order flow and are not "
            "implemented; place the entry and the stop/target as separate orders"
        )

    def cancel(self, order_id: str) -> bool:
        self._ensure_orders_allowed()
        if not str(order_id or "").strip():
            raise BrokerOrderError("order id is required")
        self._request(
            "DELETE",
            f"/trade/v2/orders/{order_id}",
            params={"AccountKey": self.account_key()},
        )
        return True
