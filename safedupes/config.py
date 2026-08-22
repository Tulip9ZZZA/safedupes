"""Configuration management for SafeDupes."""

import os
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any


@dataclass(frozen=True)
class Config:
    """Operational settings for the local-only SafeDupes application."""

    database_path: Path = field(default_factory=lambda: Path.home() / ".safedupes" / "safedupes.db")
    quarantine_root: Path = field(default_factory=lambda: Path.home() / ".safedupes" / "quarantine")
    hash_chunk_size: int = 1024 * 1024
    hash_algorithm: str = "sha256"
    max_workers: int = 4
    follow_symlinks: bool = False
    exclude_patterns: tuple[str, ...] = field(
        default_factory=lambda: ("@*", "*.tmp", "*.temp", "Thumbs.db", ".DS_Store")
    )
    web_host: str = "127.0.0.1"
    web_port: int = 8000
    demo_mode: bool = False

    @classmethod
    def from_env(cls) -> "Config":
        """Load supported operational settings from environment variables."""

        values: dict[str, Any] = {}
        mapping = {
            "SAFEDUPES_DATABASE_PATH": ("database_path", Path),
            "SAFEDUPES_QUARANTINE_ROOT": ("quarantine_root", Path),
            "SAFEDUPES_HASH_CHUNK_SIZE": ("hash_chunk_size", int),
            "SAFEDUPES_MAX_WORKERS": ("max_workers", int),
            "SAFEDUPES_WEB_HOST": ("web_host", str),
            "SAFEDUPES_WEB_PORT": ("web_port", int),
        }
        for env_name, (field_name, converter) in mapping.items():
            raw_value = os.getenv(env_name)
            if raw_value:
                values[field_name] = converter(raw_value)
        if os.getenv("SAFEDUPES_DEMO_MODE", "").lower() in {"1", "true", "yes"}:
            values["demo_mode"] = True
        return cls(**values)

    @property
    def manifest_root(self) -> Path:
        """Return the local directory used for durable quarantine audit manifests."""

        return self.database_path.parent / "manifests"

    def ensure_directories(self) -> None:
        """Create local storage directories required by SafeDupes."""

        self.database_path.parent.mkdir(parents=True, exist_ok=True)
        self.quarantine_root.mkdir(parents=True, exist_ok=True)
        self.manifest_root.mkdir(parents=True, exist_ok=True)


default_config = Config.from_env()
