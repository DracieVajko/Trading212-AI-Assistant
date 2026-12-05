"""Interactive Brokers Client Portal Web API adapter.

Talks to the local Client Portal Gateway (default
``https://localhost:5000/v1/api``), which owns the login session. The adapter
never stores IBKR credentials; it reuses the gateway's session cookie and an
optional SSO bearer token.

Environment:
  IBKR_BASE_URL           gateway base (default https://localhost:5000/v1/api)
  IBKR_ACCOUNT_ID         trading account (default: first from /portfolio/accounts)
  IBKR_GATEWAY_TOKEN      optional SSO bearer token
  IBKR_PAPER              force paper (1) / live (0); default: detect from the
                          account id ("DU..." is a paper account)
  IBKR_LIVE_ORDER_ENABLED live order kill switch
  IBKR_LIVE_ACK           must equal I_UNDERSTAND_LIVE_TRADING

Endpoints used (verified against IBKR Web API docs, 2026-12-05):
  GET  /portfolio/accounts
  GET  /portfolio/{accountId}/positions/{page}
  GET  /portfolio/{accountId}/summary
  GET  /iserver/secdef/search?symbol=...
  GET  /iserver/account/orders
  GET  /iserver/auth/status
  POST /iserver/account/{accountId}/orders
  DELETE /iserver/account/{accountId}/order/{orderId}
"""

from __future__ import annotations

import os
import time
from typing import Any

from investment_engine.brokers.base import (
    BrokerConfigError,
    BrokerOrderError,
    BrokerSummary,
    Holding,
)

DEFAULT_BASE = "https://localhost:5000/v1/api"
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
}


class IBKRBrokerAdapter:
    """Read/write adapter for IBKR through the local Client Portal Gateway."""

    name = "ibkr"
    supports_orders = True
    verification = "unverified"

    def __init__(
        self,
        *,
        base_url: str | None = None,
        account_id: str | None = None,
        token: str | None = None,
        verify_tls: bool = False,
        timeout: float = 20.0,
        fx_to_eur: dict[str, float] | None = None,
        session: Any | None = None,
    ) -> None:
        self.base_url = (
            base_url or os.getenv("IBKR_BASE_URL") or DEFAULT_BASE
        ).rstrip("/")
        self._account = account_id or os.getenv("IBKR_ACCOUNT_ID") or ""
        self._token = token if token is not None else os.getenv("IBKR_GATEWAY_TOKEN", "")
        self._verify = bool(verify_tls)
        self._timeout = float(timeout)
        self._fx = dict(fx_to_eur) if fx_to_eur else dict(_STATIC_FX_TO_EUR)
        self._session = session
        self._accounts_cache: list[dict[str, Any]] | None = None

    # ------------------------------------------------------------------ config
    def _headers(self) -> dict[str, str]:
        headers = {"Accept": "application/json"}
        if self._token:
            headers["Authorization"] = f"Bearer {self._token}"
        return headers

    @property
    def environment(self) -> str:
        return "paper" if self._is_paper() else "live"

    def _is_paper(self) -> bool:
        override = os.getenv("IBKR_PAPER")
        if override is not None and override.strip() != "":
            return override.strip() not in ("0", "false", "False", "no")
        account = self._account or ""
        if not account:
            try:
                account = self.account_id()
            except Exception:
                return True
        return str(account).upper().startswith("DU")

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

        if not self._verify:
            try:
                import urllib3

                urllib3.disable_warnings(urllib3.exceptions.InsecureRequestWarning)
            except Exception:
                pass
        if self._session is None:
            self._session = requests.Session()
        url = f"{self.base_url}{path}"
        try:
            response = self._session.request(
                method,
                url,
                headers=self._headers(),
                params=params,
                json=json_body,
                timeout=self._timeout,
                verify=self._verify,
            )
        except Exception as exc:
            raise BrokerOrderError(
                "IBKR gateway unreachable: start the Client Portal Gateway and "
                f"log in ({type(exc).__name__})"
            ) from None
        if response.status_code >= 400:
            message = ""
            try:
                payload = response.json()
                if isinstance(payload, dict):
                    message = str(payload.get("error") or payload.get("message") or "")
            except Exception:
                message = ""
            raise BrokerOrderError(
                f"IBKR HTTP {response.status_code}: {message[:200] or 'request rejected'}"
            )
        if response.status_code == 204 or not response.content:
            return None
        payload = response.json()
        if isinstance(payload, dict) and payload.get("error"):
            raise BrokerOrderError(f"IBKR error: {str(payload['error'])[:200]}")
        return payload

    # ------------------------------------------------------------------- read
    def _fx_rate(self, currency: str) -> tuple[float, str]:
        code = str(currency or "USD").strip().upper()
        if code == "EUR":
            return 1.0, "EUR"
        rate = self._fx.get(code)
        if rate and rate > 0:
            return float(rate), "static-fallback"
        return 1.0, "unresolved-native"

    def accounts(self) -> list[dict[str, Any]]:
        if self._accounts_cache is None:
            rows = self._request("GET", "/portfolio/accounts") or []
            self._accounts_cache = [r for r in rows if isinstance(r, dict)]
        return list(self._accounts_cache)

    def account_id(self) -> str:
        if self._account:
            return self._account
        rows = self.accounts()
        if not rows:
            raise BrokerConfigError(
                "IBKR: no portfolio accounts; is the gateway logged in?"
            )
        self._account = str(rows[0].get("accountId") or rows[0].get("id") or "")
        if not self._account:
            raise BrokerConfigError("IBKR: account id missing in /portfolio/accounts")
        return self._account

    def auth_status(self) -> dict[str, Any]:
        status = self._request("GET", "/iserver/auth/status") or {}
        return {
            "authenticated": bool(status.get("authenticated")),
            "connected": bool(status.get("connected")),
            "competing": bool(status.get("competing")),
        }

    def positions(self) -> list[Holding]:
        account = self.account_id()
        holdings: list[Holding] = []
        page = 0
        while page < 50:
            rows = self._request(
                "GET", f"/portfolio/{account}/positions/{page}"
            ) or []
            if not isinstance(rows, list) or not rows:
                break
            for row in rows:
                if not isinstance(row, dict):
                    continue
                currency = str(row.get("currency") or "USD").upper()
                rate, _ = self._fx_rate(currency)
                try:
                    quantity = float(row.get("position") or 0.0)
                    average = float(row.get("avgPrice") or row.get("avgCost") or 0.0)
                    value = float(row.get("mktValue") or 0.0)
                except (TypeError, ValueError):
                    continue
                symbol = str(
                    row.get("contractDesc") or row.get("ticker") or ""
                ).upper()
                if not symbol:
                    continue
                holdings.append(
                    Holding(
                        symbol=symbol,
                        quantity=quantity,
                        average_price=average or None,
                        currency=currency,
                        market_value_eur=round(value * rate, 2),
                        name=str(row.get("companyHeader") or symbol),
                        group=str(row.get("group") or "ibkr"),
                    )
                )
            if len(rows) < 100:
                break
            page += 1
        return holdings

    @staticmethod
    def _amount(field: Any) -> float | None:
        if isinstance(field, dict):
            try:
                return float(field.get("amount"))
            except (TypeError, ValueError):
                return None
        try:
            return float(field)
        except (TypeError, ValueError):
            return None

    def account_summary(self) -> BrokerSummary:
        account = self.account_id()
        summary = self._request("GET", f"/portfolio/{account}/summary") or {}
        currency = str(summary.get("currency") or "USD").upper()
        rate, source = self._fx_rate(currency)
        equity = self._amount(summary.get("netliquidation"))
        cash = self._amount(summary.get("totalcashvalue"))
        positions = self.positions()
        notes = [f"native currency {currency}", f"account {account}"]
        if equity is None:
            equity = sum(h.market_value_eur or 0.0 for h in positions) / (rate or 1.0)
            notes.append("equity derived from positions (summary field missing)")
        notes.append(f"fx {currency}->EUR {rate:.4f} ({source})")
        if source == "unresolved-native":
            notes.append("WARNING: values are native, not converted to EUR")
        return BrokerSummary(
            broker=self.name,
            environment=self.environment,
            total_equity_eur=round(float(equity) * rate, 2),
            cash_eur=round(float(cash or 0.0) * rate, 2),
            positions=positions,
            notes=notes,
        )

    def order_history(self, limit: int = 100) -> list[dict[str, Any]]:
        payload = self._request("GET", "/iserver/account/orders") or {}
        rows = payload.get("orders") if isinstance(payload, dict) else payload
        out: list[dict[str, Any]] = []
        for row in (rows or [])[: max(1, int(limit))]:
            if not isinstance(row, dict):
                continue
            out.append(
                {
                    "id": row.get("orderId") or row.get("order_id"),
                    "symbol": str(row.get("ticker") or row.get("symbol") or "").upper(),
                    "side": row.get("side"),
                    "quantity": row.get("totalSize") or row.get("quantity"),
                    "filled_quantity": row.get("filledQuantity")
                    or row.get("cumFill"),
                    "type": row.get("orderType") or row.get("origOrderType"),
                    "status": row.get("status") or row.get("order_status"),
                    "submitted_at": row.get("lastExecutionTime")
                    or row.get("submitted"),
                }
            )
        return out

    def search_contract(self, symbol: str) -> dict[str, Any]:
        ticker = str(symbol or "").strip().upper()
        if not ticker:
            raise BrokerOrderError("symbol is required")
        rows = self._request(
            "GET", "/iserver/secdef/search", params={"symbol": ticker}
        ) or []
        candidates = [r for r in rows if isinstance(r, dict) and r.get("conid")]
        if not candidates:
            raise BrokerOrderError(f"IBKR: no contract found for {ticker}")
        for row in candidates:
            if str(row.get("secType") or "").upper() in ("STK", "ETF"):
                return row
        return candidates[0]

    # ------------------------------------------------------------------ write
    def _ensure_orders_allowed(self) -> None:
        if self._is_paper():
            return
        if os.getenv("IBKR_LIVE_ORDER_ENABLED", "").strip() != "1":
            raise BrokerOrderError(
                "live IBKR orders disabled: set IBKR_LIVE_ORDER_ENABLED=1"
            )
        if os.getenv("IBKR_LIVE_ACK", "").strip() != LIVE_ACK:
            raise BrokerOrderError(
                f"live IBKR orders disabled: set IBKR_LIVE_ACK={LIVE_ACK}"
            )

    @staticmethod
    def _side(value: Any) -> str:
        side = str(value or "buy").strip().upper()
        if side not in ("BUY", "SELL"):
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

    def _order_ticket(self, symbol: str, quantity: float, side: str) -> dict[str, Any]:
        contract = self.search_contract(symbol)
        try:
            conid = int(contract["conid"])
        except (KeyError, TypeError, ValueError):
            raise BrokerOrderError("IBKR: contract has no numeric conid") from None
        return {
            "acctId": self.account_id(),
            "conid": conid,
            "orderType": "MKT",
            "side": side,
            "quantity": self._qty(quantity),
            "tif": "DAY",
        }

    def place_market_order(
        self, symbol: str, quantity: float, **kwargs: Any
    ) -> dict[str, Any]:
        self._ensure_orders_allowed()
        ticket = self._order_ticket(symbol, quantity, self._side(kwargs.get("side")))
        return self._request(
            "POST",
            f"/iserver/account/{self.account_id()}/orders",
            json_body={"orders": [ticket]},
        )

    def place_bracket(
        self, symbol: str, quantity: float, stop: float, target: float, **kwargs: Any
    ) -> dict[str, Any]:
        self._ensure_orders_allowed()
        try:
            stop_price = float(stop)
            target_price = float(target)
        except (TypeError, ValueError):
            raise BrokerOrderError("stop and target must be numbers") from None
        if stop_price <= 0 or target_price <= 0:
            raise BrokerOrderError("stop and target must be positive")

        side = self._side(kwargs.get("side"))
        parent = self._order_ticket(symbol, quantity, side)
        exit_side = "SELL" if side == "BUY" else "BUY"
        # cOID must be unique for 24h; child orders reference it via parentId.
        coid = f"pai-{int(time.time())}-{parent['conid']}"
        parent["cOID"] = coid
        take_profit = {
            "acctId": parent["acctId"],
            "conid": parent["conid"],
            "orderType": "LMT",
            "side": exit_side,
            "quantity": parent["quantity"],
            "tif": "GTC",
            "price": target_price,
            "parentId": coid,
        }
        stop_loss = {
            "acctId": parent["acctId"],
            "conid": parent["conid"],
            "orderType": "STP",
            "side": exit_side,
            "quantity": parent["quantity"],
            "tif": "GTC",
            "price": stop_price,
            "parentId": coid,
        }
        return self._request(
            "POST",
            f"/iserver/account/{self.account_id()}/orders",
            json_body={"orders": [parent, take_profit, stop_loss]},
        )

    def cancel(self, order_id: str) -> bool:
        self._ensure_orders_allowed()
        if not str(order_id or "").strip():
            raise BrokerOrderError("order id is required")
        self._request(
            "DELETE", f"/iserver/account/{self.account_id()}/order/{order_id}"
        )
        return True
