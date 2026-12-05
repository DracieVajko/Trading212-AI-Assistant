"""Investment Engine Research Package.

Heavy submodules (yfinance, scipy, pandas) load lazily: importing
``investment_engine.research.price_store`` must not drag in the whole research
stack. The public names below stay importable through PEP 562 ``__getattr__``.
"""

from __future__ import annotations

from importlib import import_module

_LAZY: dict[str, str] = {
    "EXI2RegimeAnalyzer": "market_regime",
    "RegimeResult": "market_regime",
    "RegimeThresholds": "market_regime",
    "TimeframeConfig": "market_regime",
    "NewsItem": "news_engine",
    "StrictNewsFetcher": "news_engine",
    "analyze_news_sentiment": "news_engine",
    "Extremum": "peak_valley",
    "FibonacciLevels": "peak_valley",
    "KeyLevel": "peak_valley",
    "PeakValleyDetector": "peak_valley",
    "PriceStructure": "peak_valley",
    "analyze_price_structure": "peak_valley",
    "FinVizEnrichment": "technical_analysis",
    "IndicatorConfig": "technical_analysis",
    "TechnicalAnalyzer": "technical_analysis",
    "compute_derived_metrics": "technical_analysis",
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
