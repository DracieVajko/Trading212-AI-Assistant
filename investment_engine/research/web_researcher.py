"""Compatibility shim — canonical code lives in web_researcher_helpers / web_researcher_core."""

import investment_engine.research.web_researcher_helpers as _wh
import investment_engine.research.web_researcher_core as _wc

globals().update({k: v for k, v in _wh.__dict__.items() if not k.startswith("__")})
globals().update({k: v for k, v in _wc.__dict__.items() if not k.startswith("__")})
__all__ = [k for k in globals() if not k.startswith("__")]
