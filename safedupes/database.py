"""SQLite database layer for SafeDupes."""

import json
import sqlite3
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path

from .config import Config, default_config
from .models import (
    DuplicateGroup,
    FileRecord,
    QuarantineAction,
    QuarantineStatus,
    RestoreAction,
    Scan,
    ScanStatus,
)

SCHEMA_VERSION = 1

SCHEMA = f"""
-- Schema version tracking
CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY
);

INSERT OR REPLACE INTO schema_version (version) VALUES ({SCHEMA_VERSION});

-- Scans table
CREATE TABLE IF NOT EXISTS scans (
    id TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    roots TEXT NOT NULL,  -- JSON array
    status TEXT NOT NULL,
    files_scanned INTEGER DEFAULT 0,
    total_bytes INTEGER DEFAULT 0,
    duplicate_groups INTEGER DEFAULT 0,
    recoverable_bytes INTEGER DEFAULT 0,
    error_message TEXT
);

CREATE INDEX IF NOT EXISTS idx_scans_created ON scans(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_scans_status ON scans(status);

-- Files table
CREATE TABLE IF NOT EXISTS files (
    id TEXT PRIMARY KEY,
    scan_id TEXT NOT NULL,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime REAL NOT NULL,
    digest TEXT,
    hash_algorithm TEXT DEFAULT 'sha256',
    file_type TEXT,
    is_symlink INTEGER DEFAULT 0,
    is_hardlink INTEGER DEFAULT 0,
    inode INTEGER,
    error_message TEXT,
    FOREIGN KEY (scan_id) REFERENCES scans(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_files_scan_id ON files(scan_id);
CREATE INDEX IF NOT EXISTS idx_files_size ON files(size);
CREATE INDEX IF NOT EXISTS idx_files_digest ON files(digest);
CREATE INDEX IF NOT EXISTS idx_files_path ON files(path);

-- Duplicate groups table
CREATE TABLE IF NOT EXISTS duplicate_groups (
    id TEXT PRIMARY KEY,
    scan_id TEXT NOT NULL,
    digest TEXT NOT NULL,
    size INTEGER NOT NULL,
    count INTEGER NOT NULL,
    keeper_recommendation TEXT,
    recommendation_reason TEXT,
    FOREIGN KEY (scan_id) REFERENCES scans(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_groups_scan_id ON duplicate_groups(scan_id);
CREATE INDEX IF NOT EXISTS idx_groups_digest ON duplicate_groups(digest);

-- Group membership (which files belong to which group)
CREATE TABLE IF NOT EXISTS group_members (
    group_id TEXT NOT NULL,
    file_id TEXT NOT NULL,
    PRIMARY KEY (group_id, file_id),
    FOREIGN KEY (group_id) REFERENCES duplicate_groups(id) ON DELETE CASCADE,
    FOREIGN KEY (file_id) REFERENCES files(id) ON DELETE CASCADE
);

-- Quarantine actions table
CREATE TABLE IF NOT EXISTS quarantine_actions (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    original_path TEXT NOT NULL,
    quarantine_path TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime REAL NOT NULL,
    digest TEXT NOT NULL,
    action_time TEXT NOT NULL,
    manifest_path TEXT NOT NULL,
    status TEXT NOT NULL,
    error_message TEXT,
    FOREIGN KEY (group_id) REFERENCES duplicate_groups(id)
);

CREATE INDEX IF NOT EXISTS idx_quarantine_group ON quarantine_actions(group_id);
CREATE INDEX IF NOT EXISTS idx_quarantine_time ON quarantine_actions(action_time DESC);

-- Restore actions table
CREATE TABLE IF NOT EXISTS restore_actions (
    id TEXT PRIMARY KEY,
    manifest_path TEXT NOT NULL,
    action_time TEXT NOT NULL,
    files_restored INTEGER DEFAULT 0,
    files_failed INTEGER DEFAULT 0,
    conflicts_detected INTEGER DEFAULT 0,
    error_message TEXT
);

CREATE INDEX IF NOT EXISTS idx_restore_time ON restore_actions(action_time DESC);
"""


class Database:
    """SQLite database manager for SafeDupes."""

    def __init__(self, db_path: Path | None = None, config: Config | None = None):
        """Initialize database connection.

        Args:
            db_path: Path to database file (default from config)
            config: Configuration instance
        """
        if config is None:
            config = default_config

        self.db_path = db_path or config.database_path
        self._ensure_schema()

    def _ensure_schema(self) -> None:
        """Ensure database directory and schema exist."""
        self.db_path.parent.mkdir(parents=True, exist_ok=True)

        with self.connection() as conn:
            conn.executescript(SCHEMA)
            conn.commit()

    @staticmethod
    def _decode_roots(raw_roots: str) -> list[str]:
        """Decode stored scan roots without evaluating database data as code."""
        try:
            roots = json.loads(raw_roots)
        except json.JSONDecodeError:
            return []
        return [root for root in roots if isinstance(root, str)] if isinstance(roots, list) else []

    @contextmanager
    def connection(self) -> Iterator[sqlite3.Connection]:
        """Get a database connection with WAL mode enabled.

        Yields:
            sqlite3.Connection configured for this database
        """
        conn = sqlite3.connect(str(self.db_path))
        conn.row_factory = sqlite3.Row
        # Enable WAL mode for better concurrent reads
        conn.execute("PRAGMA journal_mode=WAL")
        conn.execute("PRAGMA foreign_keys=ON")
        try:
            yield conn
        finally:
            conn.close()

    def save_scan(self, scan: Scan) -> None:
        """Save or update a scan record.

        Args:
            scan: Scan object to save
        """
        with self.connection() as conn:
            conn.execute(
                """
                INSERT OR REPLACE INTO scans
                (id, created_at, roots, status, files_scanned, total_bytes,
                 duplicate_groups, recoverable_bytes, error_message)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
                (
                    scan.id,
                    scan.created_at.isoformat(),
                    json.dumps(scan.roots),
                    scan.status.value,
                    scan.files_scanned,
                    scan.total_bytes,
                    scan.duplicate_groups,
                    scan.recoverable_bytes,
                    scan.error_message,
                ),
            )
            conn.commit()

    def save_file_records(self, records: list[FileRecord]) -> None:
        """Save multiple file records.

        Args:
            records: List of FileRecord objects
        """
        with self.connection() as conn:
            for record in records:
                conn.execute(
                    """
                    INSERT OR REPLACE INTO files
                    (id, scan_id, path, size, mtime, digest, hash_algorithm,
                     file_type, is_symlink, is_hardlink, inode, error_message)
                    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                    (
                        record.id,
                        record.scan_id,
                        record.path,
                        record.size,
                        record.mtime,
                        record.digest,
                        record.hash_algorithm,
                        record.file_type,
                        1 if record.is_symlink else 0,
                        1 if record.is_hardlink else 0,
                        record.inode,
                        record.error_message,
                    ),
                )
            conn.commit()

    def save_duplicate_groups(self, groups: list[DuplicateGroup]) -> None:
        """Save duplicate groups and their memberships.

        Args:
            groups: List of DuplicateGroup objects
        """
        with self.connection() as conn:
            for group in groups:
                conn.execute(
                    """
                    INSERT OR REPLACE INTO duplicate_groups
                    (id, scan_id, digest, size, count, keeper_recommendation, recommendation_reason)
                    VALUES (?, ?, ?, ?, ?, ?, ?)
                """,
                    (
                        group.id,
                        group.scan_id,
                        group.digest,
                        group.size,
                        group.count,
                        group.keeper_recommendation,
                        group.recommendation_reason,
                    ),
                )

                # Save group memberships
                for file_record in group.files:
                    conn.execute(
                        """
                        INSERT OR IGNORE INTO group_members (group_id, file_id)
                        VALUES (?, ?)
                    """,
                        (group.id, file_record.id),
                    )

            conn.commit()

    def get_scan(self, scan_id: str) -> Scan | None:
        """Get a scan by ID.

        Args:
            scan_id: Scan UUID

        Returns:
            Scan object or None if not found
        """
        with self.connection() as conn:
            row = conn.execute("SELECT * FROM scans WHERE id = ?", (scan_id,)).fetchone()

            if not row:
                return None

            return Scan(
                id=row["id"],
                created_at=datetime.fromisoformat(row["created_at"]),
                roots=self._decode_roots(row["roots"]),
                status=ScanStatus(row["status"]),
                files_scanned=row["files_scanned"],
                total_bytes=row["total_bytes"],
                duplicate_groups=row["duplicate_groups"],
                recoverable_bytes=row["recoverable_bytes"],
                error_message=row["error_message"],
            )

    def get_scans(self, limit: int = 10) -> list[Scan]:
        """Get recent scans.

        Args:
            limit: Maximum number of scans to return

        Returns:
            List of Scan objects
        """
        with self.connection() as conn:
            rows = conn.execute(
                "SELECT * FROM scans ORDER BY created_at DESC LIMIT ?", (limit,)
            ).fetchall()

            return [
                Scan(
                    id=row["id"],
                    created_at=datetime.fromisoformat(row["created_at"]),
                    roots=self._decode_roots(row["roots"]),
                    status=ScanStatus(row["status"]),
                    files_scanned=row["files_scanned"],
                    total_bytes=row["total_bytes"],
                    duplicate_groups=row["duplicate_groups"],
                    recoverable_bytes=row["recoverable_bytes"],
                    error_message=row["error_message"],
                )
                for row in rows
            ]

    def get_files_for_scan(self, scan_id: str) -> list[FileRecord]:
        """Get all file records for a scan.

        Args:
            scan_id: Scan UUID

        Returns:
            List of FileRecord objects
        """
        with self.connection() as conn:
            rows = conn.execute("SELECT * FROM files WHERE scan_id = ?", (scan_id,)).fetchall()

            return [
                FileRecord(
                    id=row["id"],
                    scan_id=row["scan_id"],
                    path=row["path"],
                    size=row["size"],
                    mtime=row["mtime"],
                    digest=row["digest"] or "",
                    hash_algorithm=row["hash_algorithm"] or "sha256",
                    file_type=row["file_type"],
                    is_symlink=bool(row["is_symlink"]),
                    is_hardlink=bool(row["is_hardlink"]),
                    inode=row["inode"] or 0,
                    error_message=row["error_message"],
                )
                for row in rows
            ]

    def get_duplicate_groups_for_scan(self, scan_id: str) -> list[DuplicateGroup]:
        """Get duplicate groups for a scan with their member files.

        Args:
            scan_id: Scan UUID

        Returns:
            List of DuplicateGroup objects with files populated
        """
        with self.connection() as conn:
            # Get groups
            group_rows = conn.execute(
                "SELECT * FROM duplicate_groups WHERE scan_id = ?", (scan_id,)
            ).fetchall()

            groups = []
            for g_row in group_rows:
                # Get member files for this group
                file_rows = conn.execute(
                    """
                    SELECT f.* FROM files f
                    JOIN group_members gm ON f.id = gm.file_id
                    WHERE gm.group_id = ?
                """,
                    (g_row["id"],),
                ).fetchall()

                files = [
                    FileRecord(
                        id=row["id"],
                        scan_id=row["scan_id"],
                        path=row["path"],
                        size=row["size"],
                        mtime=row["mtime"],
                        digest=row["digest"] or "",
                        hash_algorithm=row["hash_algorithm"] or "sha256",
                        file_type=row["file_type"],
                        is_symlink=bool(row["is_symlink"]),
                        is_hardlink=bool(row["is_hardlink"]),
                        inode=row["inode"] or 0,
                        error_message=row["error_message"],
                    )
                    for row in file_rows
                ]

                group = DuplicateGroup(
                    id=g_row["id"],
                    scan_id=g_row["scan_id"],
                    digest=g_row["digest"],
                    size=g_row["size"],
                    count=g_row["count"],
                    files=files,
                    keeper_recommendation=g_row["keeper_recommendation"],
                    recommendation_reason=g_row["recommendation_reason"],
                )
                groups.append(group)

            return groups

    def save_quarantine_action(self, action: QuarantineAction) -> None:
        """Save a quarantine action record.

        Args:
            action: QuarantineAction to save
        """
        with self.connection() as conn:
            conn.execute(
                """
                INSERT INTO quarantine_actions
                (id, group_id, original_path, quarantine_path, size, mtime,
                 digest, action_time, manifest_path, status, error_message)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
                (
                    action.id,
                    action.group_id,
                    action.original_path,
                    action.quarantine_path,
                    action.size,
                    action.mtime,
                    action.digest,
                    action.action_time.isoformat(),
                    action.manifest_path,
                    action.status.value,
                    action.error_message,
                ),
            )
            conn.commit()

    def get_quarantine_actions(self, limit: int = 50) -> list[QuarantineAction]:
        """Get recent quarantine actions.

        Args:
            limit: Maximum number of actions to return

        Returns:
            List of QuarantineAction objects
        """
        with self.connection() as conn:
            rows = conn.execute(
                "SELECT * FROM quarantine_actions ORDER BY action_time DESC LIMIT ?", (limit,)
            ).fetchall()

            return [
                QuarantineAction(
                    id=row["id"],
                    group_id=row["group_id"],
                    original_path=row["original_path"],
                    quarantine_path=row["quarantine_path"],
                    size=row["size"],
                    mtime=row["mtime"],
                    digest=row["digest"],
                    action_time=datetime.fromisoformat(row["action_time"]),
                    manifest_path=row["manifest_path"],
                    status=QuarantineStatus(row["status"]),
                    error_message=row["error_message"],
                )
                for row in rows
            ]

    def save_restore_action(self, action: RestoreAction) -> None:
        """Save a restore action record.

        Args:
            action: RestoreAction to save
        """
        with self.connection() as conn:
            conn.execute(
                """
                INSERT INTO restore_actions
                (id, manifest_path, action_time, files_restored, files_failed,
                 conflicts_detected, error_message)
                VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
                (
                    action.id,
                    action.manifest_path,
                    action.action_time.isoformat(),
                    action.files_restored,
                    action.files_failed,
                    action.conflicts_detected,
                    action.error_message,
                ),
            )
            conn.commit()

    def get_restore_actions(self, limit: int = 50) -> list[RestoreAction]:
        """Get recent restore actions.

        Args:
            limit: Maximum number of actions to return

        Returns:
            List of RestoreAction objects
        """
        with self.connection() as conn:
            rows = conn.execute(
                "SELECT * FROM restore_actions ORDER BY action_time DESC LIMIT ?", (limit,)
            ).fetchall()

            return [
                RestoreAction(
                    id=row["id"],
                    manifest_path=row["manifest_path"],
                    action_time=datetime.fromisoformat(row["action_time"]),
                    files_restored=row["files_restored"],
                    files_failed=row["files_failed"],
                    conflicts_detected=row["conflicts_detected"],
                    error_message=row["error_message"],
                )
                for row in rows
            ]

    def update_scan_stats(
        self, scan_id: str, duplicate_groups: int, recoverable_bytes: int
    ) -> None:
        """Update scan statistics after duplicate analysis.

        Args:
            scan_id: Scan UUID
            duplicate_groups: Number of duplicate groups found
            recoverable_bytes: Total recoverable bytes
        """
        with self.connection() as conn:
            conn.execute(
                """
                UPDATE scans
                SET duplicate_groups = ?, recoverable_bytes = ?
                WHERE id = ?
            """,
                (duplicate_groups, recoverable_bytes, scan_id),
            )
            conn.commit()
