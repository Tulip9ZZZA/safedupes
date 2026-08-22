"""Manifest creation, verification, and non-overwriting restore operations."""

import json
import os
import tempfile
import uuid
from datetime import datetime
from pathlib import Path
from typing import Any

from .config import Config, default_config
from .errors import RestoreError
from .hashing import compute_hash
from .models import QuarantineAction, QuarantineStatus, RestoreAction


def create_manifest(actions: list[QuarantineAction], manifest_dir: Path | None = None) -> str:
    """Write a durable, atomically published audit manifest for successful actions."""

    target_dir = manifest_dir or default_config.manifest_root
    target_dir.mkdir(parents=True, exist_ok=True)
    timestamp = datetime.now().strftime("%Y%m%d_%H%M%S")
    manifest_path = target_dir / f"quarantine_{timestamp}_{uuid.uuid4().hex[:8]}.json"
    manifest_data: dict[str, Any] = {
        "version": 1,
        "created_at": datetime.now().isoformat(),
        "actions": [
            {
                "original_path": action.original_path,
                "quarantine_path": action.quarantine_path,
                "size": action.size,
                "mtime": action.mtime,
                "digest": action.digest,
                "group_id": action.group_id,
            }
            for action in actions
            if action.status == QuarantineStatus.SUCCESS
        ],
        "summary": {
            "total_files": len(actions),
            "successful": sum(action.status == QuarantineStatus.SUCCESS for action in actions),
            "failed": sum(action.status == QuarantineStatus.FAILED for action in actions),
        },
    }
    descriptor, temporary_name = tempfile.mkstemp(
        dir=target_dir, prefix=".safedupes_manifest_", suffix=".tmp"
    )
    temporary_path = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as manifest_file:
            json.dump(manifest_data, manifest_file, indent=2, sort_keys=True)
            manifest_file.flush()
            os.fsync(manifest_file.fileno())
        os.replace(temporary_path, manifest_path)
    except OSError as error:
        temporary_path.unlink(missing_ok=True)
        raise RestoreError(f"Unable to create manifest: {error}", str(manifest_path)) from error
    for action in actions:
        action.manifest_path = str(manifest_path)
    return str(manifest_path)


def load_manifest(manifest_path: str) -> dict[str, Any]:
    """Load and validate the minimum structure of a SafeDupes manifest."""

    path = Path(manifest_path)
    if not path.is_file():
        raise RestoreError(f"Manifest not found: {manifest_path}", manifest_path)
    try:
        with path.open("r", encoding="utf-8") as manifest_file:
            data: Any = json.load(manifest_file)
    except (OSError, json.JSONDecodeError) as error:
        raise RestoreError(f"Invalid manifest: {error}", manifest_path) from error
    if not isinstance(data, dict) or not isinstance(data.get("actions"), list):
        raise RestoreError("Manifest has an invalid structure", manifest_path)
    return data


def verify_quarantined_file(
    quarantine_path: str, expected_digest: str, expected_size: int, config: Config | None = None
) -> bool:
    """Return whether a file still matches its recorded SHA-256 fingerprint."""

    active_config = config or default_config
    path = Path(quarantine_path)
    try:
        return (
            path.is_file()
            and path.stat().st_size == expected_size
            and compute_hash(path, "sha256", active_config.hash_chunk_size) == expected_digest
        )
    except OSError:
        return False


def _copy_verified_without_overwrite(
    source: Path, destination: Path, expected_digest: str, expected_size: int, config: Config
) -> None:
    """Copy through a synced temporary file and publish only if destination is absent."""

    destination.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary_name = tempfile.mkstemp(
        dir=destination.parent, prefix=".safedupes_restore_", suffix=".tmp"
    )
    temporary_path = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "wb") as output_file, source.open("rb") as input_file:
            while chunk := input_file.read(config.hash_chunk_size):
                output_file.write(chunk)
            output_file.flush()
            os.fsync(output_file.fileno())
        if not verify_quarantined_file(str(temporary_path), expected_digest, expected_size, config):
            raise RestoreError("Temporary restored copy failed verification", str(destination))
        os.link(temporary_path, destination)
        temporary_path.unlink()
    except OSError as error:
        temporary_path.unlink(missing_ok=True)
        raise RestoreError(f"Could not safely restore file: {error}", str(destination)) from error


def restore_from_manifest(
    manifest_path: str, dry_run: bool = False, config: Config | None = None
) -> RestoreAction:
    """Restore manifest entries without ever overwriting an existing destination."""

    active_config = config or default_config
    action = RestoreAction(manifest_path=manifest_path, action_time=datetime.now())
    try:
        manifest = load_manifest(manifest_path)
    except RestoreError as error:
        action.error_message = str(error)
        return action

    for entry in manifest["actions"]:
        if not isinstance(entry, dict):
            action.files_failed += 1
            continue
        try:
            source = Path(str(entry["quarantine_path"]))
            destination = Path(str(entry["original_path"]))
            digest = str(entry["digest"])
            size = int(entry["size"])
        except (KeyError, TypeError, ValueError):
            action.files_failed += 1
            continue
        if destination.exists():
            action.conflicts_detected += 1
            continue
        if not verify_quarantined_file(str(source), digest, size, active_config):
            action.files_failed += 1
            continue
        if dry_run:
            action.files_restored += 1
            continue
        try:
            destination.parent.mkdir(parents=True, exist_ok=True)
            try:
                os.link(source, destination)
                source.unlink()
            except OSError:
                _copy_verified_without_overwrite(source, destination, digest, size, active_config)
                source.unlink()
            action.files_restored += 1
        except (OSError, RestoreError):
            action.files_failed += 1
    return action


def get_restore_preview(manifest_path: str) -> dict[str, Any]:
    """Return restore candidates and conflicts without changing the filesystem."""

    try:
        manifest = load_manifest(manifest_path)
    except RestoreError as error:
        return {"error": str(error)}
    preview: dict[str, Any] = {
        "created_at": manifest.get("created_at"),
        "total_files": len(manifest["actions"]),
        "files": [],
        "conflicts": [],
    }
    for entry in manifest["actions"]:
        if not isinstance(entry, dict):
            continue
        original_path = str(entry.get("original_path", ""))
        quarantine_path = str(entry.get("quarantine_path", ""))
        file_info = {
            "original_path": original_path,
            "quarantine_path": quarantine_path,
            "size": entry.get("size", 0),
            "filename": Path(original_path).name,
            "missing": not Path(quarantine_path).is_file(),
        }
        if Path(original_path).exists():
            preview["conflicts"].append(file_info)
        else:
            preview["files"].append(file_info)
    return preview
