"""Cross-platform watchdog startup entries (paths, rendering, install/remove)."""

from __future__ import annotations

from scripts import startup


def test_windows_entry_is_a_startup_shortcut():
    path = startup.entry_path(
        "windows", home="C:/Users/me", appdata="C:/Users/me/AppData/Roaming"
    )
    assert path is not None
    assert path.as_posix() == (
        "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/"
        "PortfolioAI-Watchdog.lnk"
    )
    assert startup.entry_path("windows", home="C:/Users/me", appdata="") is None


def test_linux_entry_and_desktop_file(tmp_path):
    path = startup.entry_path("linux", home=tmp_path, xdg_config=tmp_path / "cfg")
    assert path == tmp_path / "cfg" / "autostart" / "portfolio-ai-watchdog.desktop"
    repo = tmp_path / "repo"
    script = repo / "scripts" / "watchdog.py"
    python = "/usr/bin/python3"
    text = startup.render_linux(repo, python=python, script=script)
    assert text.startswith("[Desktop Entry]\n")
    assert "Name=Portfolio AI Watchdog\n" in text
    expected_exec = " ".join(
        startup._desktop_arg(part) for part in (python, str(script))
    ) + " start"
    assert f"Exec={expected_exec}\n" in text
    assert f"Path={startup._desktop_value(repo)}\n" in text
    assert "Terminal=false\n" in text
    assert "X-GNOME-Autostart-enabled=true\n" in text


def test_macos_entry_and_plist(tmp_path):
    path = startup.entry_path("macos", home=tmp_path)
    assert path == tmp_path / "Library" / "LaunchAgents" / "com.portfolioai.watchdog.plist"
    repo = tmp_path / "Invest & Co"
    script = repo / "scripts" / "watchdog.py"
    text = startup.render_macos(repo, python="/usr/bin/python3", script=script)
    assert text.startswith('<?xml version="1.0"')
    assert "<key>RunAtLoad</key><true/>" in text
    assert "<string>/usr/bin/python3</string>" in text
    assert "<string>start</string>" in text
    assert f"<string>{startup._xml(repo)}</string>" in text
    assert text.strip().endswith("</plist>")


def test_install_status_and_remove_custom_entry(tmp_path, capsys):
    entry = tmp_path / "autostart" / "portfolio-ai-watchdog.desktop"
    installed = startup.install_entry(
        tmp_path / "repo",
        python="/usr/bin/python3",
        platform="linux",
        path=entry,
    )
    assert installed == entry
    assert entry.is_file()
    state, path = startup.status(
        root=tmp_path / "repo", python="/usr/bin/python3", platform="linux", path=entry
    )
    assert (state, path) == ("installed", entry)

    entry.write_text("stale\n", encoding="utf-8")
    state, _ = startup.status(
        root=tmp_path / "repo", python="/usr/bin/python3", platform="linux", path=entry
    )
    assert state == "outdated"

    removed, removed_path = startup.remove_entry(platform="linux", path=entry)
    assert (removed, removed_path) == (True, entry)
    assert not entry.exists()
    removed, _ = startup.remove_entry(platform="linux", path=entry)
    assert removed is False


def test_install_macos_entry(tmp_path):
    entry = tmp_path / "Library" / "LaunchAgents" / "com.portfolioai.watchdog.plist"
    installed = startup.install_entry(
        tmp_path / "repo",
        python="/usr/bin/python3",
        platform="macos",
        path=entry,
    )
    assert installed == entry
    assert "<key>Label</key><string>com.portfolioai.watchdog</string>" in entry.read_text(
        encoding="utf-8"
    )


def test_watchdog_status_runs_as_a_script_and_reports_startup():
    import subprocess
    import sys
    from pathlib import Path

    repo = Path(__file__).resolve().parents[1]
    result = subprocess.run(
        [sys.executable, str(repo / "scripts" / "watchdog.py"), "status"],
        cwd=repo,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stderr
    assert "startup:" in result.stdout
