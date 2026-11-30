# Optional RL sandbox (isolated, not production)

This directory is intentionally isolated. It is NOT imported by
investment_engine/, scripts/, or portfolio_ai_assistant.py.

It exists only as a starting point if you want to experiment with
reinforcement learning (e.g. TensorTrade). It requires a separate virtual
environment with tensorflow/ray/gym installed and is not part of the
supported product surface.

See equirements-rl.txt and skeleton.py. Nothing here places orders.

