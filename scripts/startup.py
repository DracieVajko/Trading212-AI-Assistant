"""Per-user startup entries for the watchdog on Windows, macOS and Linux.

One module owns path selection, file rendering and install/removal so
``watchdog.py status`` and ``settings_cli.py startup-install`` show and create
the same entry everywhere:

- Windows: a ``.lnk`` shortcut in the Startup folder (via install_startup.ps1).
- Linux: an XDG autostart ``.desktop`` entry in ``~/.config/autostart``.
- macOS: a per-user LaunchAgent plist in ``~/Library/LaunchAgents``.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

ENTRY_STEM = "PortfolioAI-Watchdog"
LABEL = "com.portfolioai.watchdog"
APP_NAME = "Portfolio AI Watchdog"


def platform_name(platform: str | None = None) -> str:
    value = (platform or sys.platform).lower()
    if value.startswith("win"):
        return "windows"
    if value.startswith("darwin") or value.startswith("mac"):
        return "macos"
    return "linux"


def _home(home: str | Path | None) -> Path:
    return Path(home) if home is not None else Path.home()


def entry_path(
    platform: str | None = None,
    home: str | Path | None = None,
    appdata: str | None = None,
    xdg_config: str | None = None,
) -> Path | None:
    """Startup entry path for the platform, or None when it cannot be known."""
    name = platform_name(platform)
    base = _home(home)
    if name == "windows":
        roaming = appdata if appdata is not None else os.environ.get("APPDATA")
        if not roaming:
            return None
        return (
            Path(roaming)
            / "Microsoft"
            / "Windows"
            / "Start Menu"
            / "Programs"
            / "Startup"
            / f"{ENTRY_STEM}.lnk"
        )
    if name == "macos":
        return base / "Library" / "LaunchAgents" / f"{LABEL}.plist"
    config = Path(xdg_config) if xdg_config is not None else Path(
        os.environ.get("XDG_CONFIG_HOME") or (base / ".config")
    )
    return config / "autostart" / "portfolio-ai-watchdog.desktop"


def _desktop_value(text: str) -> str:
    return (
        str(text)
        .replace("\\", "\\\\")
        .replace("\n", "\\n")
        .replace("\r", "")
        .replace("\t", "\\t")
    )


def _desktop_arg(text: str) -> str:
    escaped = (
        str(text)
        .replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("`", "\\`")
        .replace("$", "\\$")
        .replace("%", "%%")
    )
    return f'"{escaped}"'


def _xml(text: str) -> str:
    return (
        str(text)
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace('"', "&quot;")
    )


def _python_for_entry(python: str | None) -> str:
    if python:
        return str(python)
    # Prefer the windowless launcher when one is available on a POSIX venv.
    executable = Path(sys.executable)
    if executable.name == "python":
        windowless = executable.with_name("pythonw")
        if windowless.is_file():
            return str(windowless)
    return str(executable)


def render_linux(root: str | Path, python: str | None = None, script: str | Path | None = None) -> str:
    root_path = Path(root)
    watchdog = Path(script) if script is not None else root_path / "scripts" / "watchdog.py"
    exec_line = " ".join(
        [
            _desktop_arg(_python_for_entry(python)),
            _desktop_arg(str(watchdog)),
            "start",
        ]
    )
    return (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Version=1.0\n"
        f"Name={APP_NAME}\n"
        "Comment=Run scheduled portfolio tasks at login (managed by Portfolio AI Assistant)\n"
        f"Exec={exec_line}\n"
        f"Path={_desktop_value(root_path)}\n"
        "Terminal=false\n"
        "X-GNOME-Autostart-enabled=true\n"
    )


def render_macos(root: str | Path, python: str | None = None, script: str | Path | None = None) -> str:
    root_path = Path(root)
    watchdog = Path(script) if script is not None else root_path / "scripts" / "watchdog.py"
    args = "".join(
        f"<string>{_xml(part)}</string>"
        for part in (_python_for_entry(python), str(watchdog), "start")
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
        '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        '<plist version="1.0">\n'
        "<dict>\n"
        f"\t<key>Label</key><string>{LABEL}</string>\n"
        f"\t<key>ProgramArguments</key><array>{args}</array>\n"
        f"\t<key>WorkingDirectory</key><string>{_xml(root_path)}</string>\n"
        "\t<key>RunAtLoad</key><true/>\n"
        "</dict>\n"
        "</plist>\n"
    )


def render_entry(
    platform: str | None,
    root: str | Path,
    python: str | None = None,
    script: str | Path | None = None,
) -> str | None:
    name = platform_name(platform)
    if name == "windows":
        return None
    if name == "macos":
        return render_macos(root, python, script)
    return render_linux(root, python, script)


def install_entry(
    root: str | Path,
    python: str | None = None,
    script: str | Path | None = None,
    platform: str | None = None,
    path: str | Path | None = None,
) -> Path:
    name = platform_name(platform)
    root_path = Path(root)
    if name == "windows":
        target = Path(path) if path is not None else entry_path(name)
        if target is None:
            raise RuntimeError("APPDATA is not set")
        installer = root_path / "scripts" / "install_startup.ps1"
        if not installer.is_file():
            raise RuntimeError(f"installer not found: {installer}")
        result = subprocess.run(
            [
                "powershell",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                str(installer),
                "-Root",
                str(root_path),
            ],
            capture_output=True,
            text=True,
        )
        if result.returncode != 0:
            detail = (result.stderr or result.stdout or "").strip()
            raise RuntimeError(detail or "install_startup.ps1 failed")
        return target
    target = Path(path) if path is not None else entry_path(name)
    if target is None:
        raise RuntimeError("startup directory is not available")
    target.parent.mkdir(parents=True, exist_ok=True)
    content = render_entry(name, root_path, python, script)
    assert content is not None
    target.write_text(content, encoding="utf-8")
    return target


def remove_entry(
    platform: str | None = None,
    path: str | Path | None = None,
) -> tuple[bool, Path | None]:
    target = Path(path) if path is not None else entry_path(platform)
    if target is None:
        return False, None
    if not target.exists():
        return False, target
    target.unlink()
    return True, target


def status(
    root: str | Path | None = None,
    python: str | None = None,
    platform: str | None = None,
    path: str | Path | None = None,
) -> tuple[str, Path | None]:
    """Return (state, path) where state is current, outdated, missing or n/a."""
    name = platform_name(platform)
    target = Path(path) if path is not None else entry_path(name)
    if target is None:
        return "not applicable", None
    if not target.is_file():
        return "missing", target
    if name in ("linux", "macos"):
        root_path = Path(root) if root is not None else Path(__file__).resolve().parents[1]
        expected = render_entry(name, root_path, python)
        try:
            current = target.read_text(encoding="utf-8") == expected
        except OSError:
            current = False
        return ("installed" if current else "outdated"), target
    return "installed", target


