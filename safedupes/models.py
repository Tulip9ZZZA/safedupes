"""Domain models for SafeDupes."""

import uuid
from dataclasses import dataclass, field
from datetime import datetime
from enum import StrEnum
from pathlib import Path


class ScanStatus(StrEnum):
    """Status of a scan operation."""

    PENDING = "pending"
    RUNNING = "running"
    COMPLETED = "completed"
    FAILED = "failed"
    CANCELLED = "cancelled"


class QuarantineStatus(StrEnum):
    """Status of a quarantine action."""

    SUCCESS = "success"
    FAILED = "failed"


@dataclass
class Scan:
    """A scan operation."""

    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    created_at: datetime = field(default_factory=datetime.now)
    roots: list[str] = field(default_factory=list)
    status: ScanStatus = ScanStatus.PENDING
    files_scanned: int = 0
    total_bytes: int = 0
    duplicate_groups: int = 0
    recoverable_bytes: int = 0
    error_message: str | None = None

    def to_dict(self) -> dict:
        """Convert to dictionary for serialization."""
        return {
            "id": self.id,
            "created_at": self.created_at.isoformat(),
            "roots": self.roots,
            "status": self.status.value,
            "files_scanned": self.files_scanned,
            "total_bytes": self.total_bytes,
            "duplicate_groups": self.duplicate_groups,
            "recoverable_bytes": self.recoverable_bytes,
            "error_message": self.error_message,
        }

    @classmethod
    def from_dict(cls, data: dict) -> "Scan":
        """Create from dictionary."""
        return cls(
            id=data["id"],
            created_at=datetime.fromisoformat(data["created_at"]),
            roots=data["roots"],
            status=ScanStatus(data["status"]),
            files_scanned=data["files_scanned"],
            total_bytes=data["total_bytes"],
            duplicate_groups=data.get("duplicate_groups", 0),
            recoverable_bytes=data.get("recoverable_bytes", 0),
            error_message=data.get("error_message"),
        )


@dataclass
class FileRecord:
    """Metadata about a scanned file."""

    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    scan_id: str = ""
    path: str = ""
    size: int = 0
    mtime: float = 0.0
    digest: str = ""
    hash_algorithm: str = "sha256"
    file_type: str | None = None
    is_symlink: bool = False
    is_hardlink: bool = False
    inode: int = 0
    error_message: str | None = None

    @property
    def path_obj(self) -> Path:
        """Get path as Path object."""
        return Path(self.path)

    @property
    def filename(self) -> str:
        """Get just the filename."""
        return self.path_obj.name

    @property
    def parent_dir(self) -> str:
        """Get parent directory."""
        return str(self.path_obj.parent)

    def to_dict(self) -> dict:
        """Convert to dictionary for serialization."""
        return {
            "id": self.id,
            "scan_id": self.scan_id,
            "path": self.path,
            "size": self.size,
            "mtime": self.mtime,
            "digest": self.digest,
            "hash_algorithm": self.hash_algorithm,
            "file_type": self.file_type,
            "is_symlink": self.is_symlink,
            "is_hardlink": self.is_hardlink,
            "inode": self.inode,
            "error_message": self.error_message,
        }

    @classmethod
    def from_dict(cls, data: dict) -> "FileRecord":
        """Create from dictionary."""
        return cls(**data)


@dataclass
class DuplicateGroup:
    """A set of exact duplicate files."""

    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    scan_id: str = ""
    digest: str = ""
    size: int = 0
    count: int = 0
    files: list[FileRecord] = field(default_factory=list)
    keeper_recommendation: str | None = None
    recommendation_reason: str | None = None

    @property
    def recoverable_bytes(self) -> int:
        """Bytes that could be recovered by keeping one copy."""
        return self.size * (self.count - 1) if self.count > 1 else 0

    @property
    def filename(self) -> str:
        """Get representative filename (from first file)."""
        return self.files[0].filename if self.files else "unknown"

    def to_dict(self) -> dict:
        """Convert to dictionary for serialization."""
        return {
            "id": self.id,
            "scan_id": self.scan_id,
            "digest": self.digest,
            "size": self.size,
            "count": self.count,
            "files": [f.to_dict() for f in self.files],
            "keeper_recommendation": self.keeper_recommendation,
            "recommendation_reason": self.recommendation_reason,
            "recoverable_bytes": self.recoverable_bytes,
        }

    @classmethod
    def from_dict(cls, data: dict, files: list[FileRecord] | None = None) -> "DuplicateGroup":
        """Create from dictionary."""
        return cls(
            id=data["id"],
            scan_id=data["scan_id"],
            digest=data["digest"],
            size=data["size"],
            count=data["count"],
            files=files or [],
            keeper_recommendation=data.get("keeper_recommendation"),
            recommendation_reason=data.get("recommendation_reason"),
        )


@dataclass
class QuarantineAction:
    """Record of a quarantined file."""

    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    group_id: str = ""
    original_path: str = ""
    quarantine_path: str = ""
    size: int = 0
    mtime: float = 0.0
    digest: str = ""
    action_time: datetime = field(default_factory=datetime.now)
    manifest_path: str = ""
    status: QuarantineStatus = QuarantineStatus.SUCCESS
    error_message: str | None = None

    def to_dict(self) -> dict:
        """Convert to dictionary for serialization."""
        return {
            "id": self.id,
            "group_id": self.group_id,
            "original_path": self.original_path,
            "quarantine_path": self.quarantine_path,
            "size": self.size,
            "mtime": self.mtime,
            "digest": self.digest,
            "action_time": self.action_time.isoformat(),
            "manifest_path": self.manifest_path,
            "status": self.status.value,
            "error_message": self.error_message,
        }

    @classmethod
    def from_dict(cls, data: dict) -> "QuarantineAction":
        """Create from dictionary."""
        return cls(
            id=data["id"],
            group_id=data["group_id"],
            original_path=data["original_path"],
            quarantine_path=data["quarantine_path"],
            size=data["size"],
            mtime=data["mtime"],
            digest=data["digest"],
            action_time=datetime.fromisoformat(data["action_time"]),
            manifest_path=data["manifest_path"],
            status=QuarantineStatus(data["status"]),
            error_message=data.get("error_message"),
        )


@dataclass
class RestoreAction:
    """Record of a restore operation."""

    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    manifest_path: str = ""
    action_time: datetime = field(default_factory=datetime.now)
    files_restored: int = 0
    files_failed: int = 0
    conflicts_detected: int = 0
    error_message: str | None = None

    def to_dict(self) -> dict:
        """Convert to dictionary for serialization."""
        return {
            "id": self.id,
            "manifest_path": self.manifest_path,
            "action_time": self.action_time.isoformat(),
            "files_restored": self.files_restored,
            "files_failed": self.files_failed,
            "conflicts_detected": self.conflicts_detected,
            "error_message": self.error_message,
        }

    @classmethod
    def from_dict(cls, data: dict) -> "RestoreAction":
        """Create from dictionary."""
        return cls(
            id=data["id"],
            manifest_path=data["manifest_path"],
            action_time=datetime.fromisoformat(data["action_time"]),
            files_restored=data["files_restored"],
            files_failed=data["files_failed"],
            conflicts_detected=data["conflicts_detected"],
            error_message=data.get("error_message"),
        )
