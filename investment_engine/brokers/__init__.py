"""Broker adapters: T212 (existing pipeline), manual files, Alpaca, IBKR, Saxo."""

from investment_engine.brokers.base import (
    BrokerAdapter,
    BrokerConfigError,
    BrokerOrderError,
    BrokerSummary,
    Holding,
)
from investment_engine.brokers.manual import ManualBrokerAdapter, load_holdings
from investment_engine.brokers.registry import BROKERS, get_broker

__all__ = [
    "BROKERS",
    "BrokerAdapter",
    "BrokerConfigError",
    "BrokerOrderError",
    "BrokerSummary",
    "Holding",
    "ManualBrokerAdapter",
    "get_broker",
    "load_holdings",
]
