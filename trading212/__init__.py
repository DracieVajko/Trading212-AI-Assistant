"""Trading 212 Integration Package.

Read-only portfolio monitoring for Trading 212. The public names stay
importable, but submodules load lazily: importing one module (for example
``trading212.portfolio``) no longer pulls in the whole package, and
``python -m trading212.integration`` does not warn about a pre-imported module.
"""

from __future__ import annotations

from importlib import import_module

_LAZY: dict[str, str] = {
    "Trading212Auth": "auth",
    "Trade212Client": "auth",
    "dump_raw_t212_diagnostics": "auth",
    "PortfolioMonitor": "portfolio",
    "parse_position": "portfolio",
    "get_live_fx_rates": "portfolio",
    "INSTRUMENT_CURRENCY_OVERRIDES": "portfolio",
    "Trading212Integration": "integration",
    "create_integration": "integration",
    "OllamaClient": "integration",
}

__all__ = sorted(_LAZY)


def __getattr__(name: str):
    module = _LAZY.get(name)
    if module is None:
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    value = getattr(import_module(f"{__name__}.{module}"), name)
    globals()[name] = value
    return value


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(__all__))
