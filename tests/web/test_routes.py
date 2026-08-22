"""Web-layer tests for the localhost SafeDupes interface."""

from fastapi.testclient import TestClient

from safedupes.config import Config
from safedupes.web import create_app


def test_health_and_empty_dashboard_are_available(tmp_path):
    """The local UI exposes a health signal and an honest empty dashboard."""

    config = Config(database_path=tmp_path / "safe.db", quarantine_root=tmp_path / "quarantine")
    client = TestClient(create_app(config))

    health = client.get("/api/health")
    dashboard = client.get("/")

    assert health.status_code == 200
    assert health.json()["status"] == "healthy"
    assert dashboard.status_code == 200
    assert "SafeDupes" in dashboard.text


def test_scan_rejects_a_missing_directory(tmp_path):
    """The UI rejects a path before attempting a real filesystem scan."""

    config = Config(database_path=tmp_path / "safe.db", quarantine_root=tmp_path / "quarantine")
    client = TestClient(create_app(config))

    response = client.post("/scan/start", data={"paths": str(tmp_path / "missing")})

    assert response.status_code == 400
    assert response.json()["success"] is False
