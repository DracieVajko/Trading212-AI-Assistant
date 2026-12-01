"""Compatibility shim — canonical code lives in news_helpers / news_fetcher."""

import investment_engine.research.news_helpers as _nh
import investment_engine.research.news_fetcher as _nf

globals().update({k: v for k, v in _nh.__dict__.items() if not k.startswith("__")})
globals().update({k: v for k, v in _nf.__dict__.items() if not k.startswith("__")})
__all__ = [k for k in globals() if not k.startswith("__")]
