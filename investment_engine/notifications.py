"""notifications.py — tiered notification dispatch (email + ntfy.sh).

Tiers:
- urgent: Reconciliation FAIL, run PARTIAL, LM Studio offline → email + ntfy
- summary: daily/weekly report (rotation_plan.md + brief) → email only
- debug: stage degraded, symbol unresolved → ntfy only (local debug)

Config (api.env):
- NOTIFY_EMAIL (sender address)
- NOTIFY_EMAIL_PASSWORD (Gmail App Password)
- NOTIFY_EMAIL_TO (recipient, comma-separated)
- NOTIFY_NTFY_TOPIC (ntfy.sh topic name, e.g. "portfolio-alerts")
- NOTIFY_ON_FAIL (1/0) — send urgent on failure
- NOTIFY_ON_COMPLETE (1/0) — send summary on successful run
- NOTIFY_DESKTOP (1/0) — also show a Windows toast (default off)

No secrets are logged. Never raises (notifications are best-effort).
"""
from __future__ import annotations

import html
import logging
import os
import smtplib
import subprocess
import tempfile
from email.mime.multipart import MIMEMultipart
from email.mime.text import MIMEText
from pathlib import Path

logger = logging.getLogger(__name__)

# PowerShell's own AppId: works without registering an application.
_TOAST_APP_ID = (
    "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe"
)


def _cfg(key: str, default: str = "") -> str:
    return str(os.getenv(key, default) or "").strip()


def _email_available() -> bool:
    return bool(_cfg("NOTIFY_EMAIL") and _cfg("NOTIFY_EMAIL_PASSWORD") and _cfg("NOTIFY_EMAIL_TO"))


def _ntfy_available() -> bool:
    return bool(_cfg("NOTIFY_NTFY_TOPIC"))


def send_email(subject: str, body: str, to: str | None = None) -> bool:
    """Send email via SMTP (Gmail default). Returns True on success."""
    sender = _cfg("NOTIFY_EMAIL")
    password = _cfg("NOTIFY_EMAIL_PASSWORD")
    recipient = to or _cfg("NOTIFY_EMAIL_TO")
    if not (sender and password and recipient):
        logger.debug("email: not configured (missing notification settings)")
        return False
    try:
        smtp_host = _cfg("NOTIFY_SMTP_HOST", "smtp.gmail.com")
        smtp_port = int(_cfg("NOTIFY_SMTP_PORT", "465") or 465)
        msg = MIMEMultipart()
        msg["From"] = sender
        msg["To"] = recipient
        msg["Subject"] = subject
        msg.attach(MIMEText(body, "plain", "utf-8"))
        with smtplib.SMTP_SSL(smtp_host, smtp_port, timeout=30) as server:
            server.login(sender, password)
            server.sendmail(sender, [r.strip() for r in recipient.split(",")], msg.as_string())
        logger.info("email: sent to %s — %s", recipient, subject)
        return True
    except Exception as exc:
        logger.warning("email: send failed: %s", type(exc).__name__)
        return False


def send_ntfy(title: str, body: str, priority: str = "default") -> bool:
    """Send push notification via ntfy.sh. Returns True on success."""
    topic = _cfg("NOTIFY_NTFY_TOPIC")
    if not topic:
        logger.debug("ntfy: not configured (NOTIFY_NTFY_TOPIC)")
        return False
    try:
        import requests
        server = _cfg("NOTIFY_NTFY_SERVER", "https://ntfy.sh")
        url = f"{server.rstrip('/')}/{topic}"
        headers = {"Title": title, "Priority": priority, "Tags": "chart_with_upwards_trend"}
        r = requests.post(url, data=body.encode("utf-8"), headers=headers, timeout=10)
        if r.status_code == 200:
            logger.info("ntfy: sent to %s — %s", topic, title)
            return True
        logger.warning("ntfy: HTTP %s", r.status_code)
        return False
    except Exception as exc:
        logger.warning("ntfy: send failed: %s", type(exc).__name__)
        return False


def _is_windows() -> bool:
    return os.name == "nt"


def _toast_xml(title: str, body: str) -> str:
    def esc(value: str) -> str:
        return html.escape(str(value or "")[:400], quote=True)

    return (
        '<toast><visual><binding template="ToastGeneric">'
        f"<text>{esc(title)}</text><text>{esc(body)}</text>"
        "</binding></visual></toast>"
    )


def send_desktop(title: str, body: str) -> bool:
    """Show a Windows toast. Off unless NOTIFY_DESKTOP=1; never raises."""
    if _cfg("NOTIFY_DESKTOP", "0") != "1":
        return False
    if not _is_windows():
        logger.debug("desktop: not Windows")
        return False
    script_path = None
    xml_path = None
    try:
        with tempfile.NamedTemporaryFile(
            "w", prefix="portfolio-toast-", suffix=".xml", delete=False, encoding="utf-8"
        ) as handle:
            handle.write(_toast_xml(title, body))
            xml_path = handle.name
        script = (
            "$ErrorActionPreference='Stop';"
            "[Windows.UI.Notifications.ToastNotificationManager, "
            "Windows.UI.Notifications, ContentType = WindowsRuntime] > $null;"
            "[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, "
            "ContentType = WindowsRuntime] > $null;"
            "$doc = New-Object Windows.Data.Xml.Dom.XmlDocument;"
            f"$doc.LoadXml((Get-Content -Raw -LiteralPath '{xml_path}'));"
            "$toast = [Windows.UI.Notifications.ToastNotification]::new($doc);"
            f"[Windows.UI.Notifications.ToastNotificationManager]::"
            f"CreateToastNotifier('{_TOAST_APP_ID}').Show($toast)"
        )
        with tempfile.NamedTemporaryFile(
            "w", prefix="portfolio-toast-", suffix=".ps1", delete=False, encoding="utf-8"
        ) as handle:
            handle.write(script)
            script_path = handle.name
        result = subprocess.run(
            [
                "powershell",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                script_path,
            ],
            capture_output=True,
            timeout=15,
        )
        if result.returncode == 0:
            logger.info("desktop: toast shown — %s", title)
            return True
        logger.debug("desktop: powershell exit %s", result.returncode)
        return False
    except Exception as exc:
        logger.debug("desktop: failed: %s", type(exc).__name__)
        return False
    finally:
        for path in (script_path, xml_path):
            if path:
                try:
                    Path(path).unlink(missing_ok=True)
                except OSError:
                    pass


def notify_urgent(subject: str, body: str) -> None:
    """Urgent tier: email + ntfy + desktop toast (if configured)."""
    if _cfg("NOTIFY_ON_FAIL", "1") == "1":
        send_email(f"[URGENT] {subject}", body)
        send_ntfy(f"URGENT: {subject}", body, priority="urgent")
        send_desktop(f"URGENT: {subject}", body)


def notify_summary(subject: str, body: str) -> None:
    """Summary tier: email + desktop toast (if configured)."""
    if _cfg("NOTIFY_ON_COMPLETE", "1") == "1":
        send_email(subject, body)
        send_desktop(subject, body)


def notify_debug(title: str, body: str) -> None:
    """Debug tier: ntfy only (if configured)."""
    send_ntfy(title, body, priority="low")
