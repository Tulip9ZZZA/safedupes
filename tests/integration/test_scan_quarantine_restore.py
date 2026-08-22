"""Integration tests for complete SafeDupes workflow."""

import json
from pathlib import Path

import pytest

from safedupes.config import Config
from safedupes.database import Database
from safedupes.grouping import find_duplicate_groups
from safedupes.manifests import create_manifest, restore_from_manifest
from safedupes.models import QuarantineStatus
from safedupes.quarantine import quarantine_group
from safedupes.scanner import scan_with_hashing


@pytest.fixture
def temp_config(tmp_path):
    """Create a test configuration with isolated directories."""
    config = Config(
        database_path=tmp_path / "test.db",
        quarantine_root=tmp_path / "quarantine",
    )
    config.ensure_directories()
    return config


@pytest.fixture
def duplicate_tree(tmp_path):
    """Create a directory tree with exact duplicates."""
    root = tmp_path / "test_archive"
    root.mkdir()

    mp3_content = b"fake mp3 content for testing duplicates"
    folder_a = root / "folder_a"
    folder_b = root / "folder_b"
    empty_dir = root / "empty"

    folder_a.mkdir()
    folder_b.mkdir()
    empty_dir.mkdir()

    (folder_a / "Gamelofi.mp3").write_bytes(mp3_content)
    (folder_b / "Gamelofi (1).mp3").write_bytes(mp3_content)
    (folder_b / "Gamelofi copy.mp3").write_bytes(mp3_content)
    (folder_a / "document.txt").write_text("unique content here")
    (empty_dir / "empty1.txt").touch()
    (empty_dir / "empty2.txt").touch()

    return root


class TestScanAndGroup:
    def test_scan_finds_all_files(self, temp_config, duplicate_tree):
        scan_result, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        assert len(file_records) == 6
        assert scan_result.files_scanned == 6

    def test_scan_computes_hashes(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        for record in file_records:
            assert record.digest is not None
            assert len(record.digest) == 64

    def test_finds_exact_duplicates(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)

        mp3_group = [g for g in groups if g.size > 0]
        empty_group = [g for g in groups if g.size == 0]

        assert len(mp3_group) == 1
        assert len(empty_group) == 1
        assert mp3_group[0].count == 3
        assert empty_group[0].count == 2


class TestQuarantine:
    def test_dry_run_does_not_move(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)
        mp3_group = [g for g in groups if g.size > 0][0]

        actions = quarantine_group(mp3_group, config=temp_config, dry_run=True)

        for file_rec in mp3_group.files:
            assert Path(file_rec.path).exists()

        for action in actions:
            assert action.status == QuarantineStatus.SUCCESS

    def test_quarantine_moves_extra_copies(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)
        mp3_group = [g for g in groups if g.size > 0][0]

        keeper_path = mp3_group.keeper_recommendation or mp3_group.files[0].path
        actions = quarantine_group(
            mp3_group, keep_path=keeper_path, config=temp_config, dry_run=False
        )

        assert Path(keeper_path).exists()

        successful_actions = [a for a in actions if a.status == QuarantineStatus.SUCCESS]
        assert len(successful_actions) == 2

        for action in successful_actions:
            assert not Path(action.original_path).exists()
            assert Path(action.quarantine_path).exists()

    def test_quarantine_creates_manifest(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)
        mp3_group = [g for g in groups if g.size > 0][0]
        keeper_path = mp3_group.keeper_recommendation or mp3_group.files[0].path

        actions = quarantine_group(
            mp3_group, keep_path=keeper_path, config=temp_config, dry_run=False
        )

        successful_actions = [a for a in actions if a.status == QuarantineStatus.SUCCESS]

        if successful_actions:
            manifest_path = create_manifest(successful_actions, temp_config.manifest_root)
            assert Path(manifest_path).exists()

            with open(manifest_path) as f:
                manifest_data = json.load(f)

            assert "actions" in manifest_data


class TestRestore:
    def test_restore_returns_files(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)
        mp3_group = [g for g in groups if g.size > 0][0]
        keeper_path = mp3_group.keeper_recommendation or mp3_group.files[0].path

        actions = quarantine_group(
            mp3_group, keep_path=keeper_path, config=temp_config, dry_run=False
        )
        successful_actions = [a for a in actions if a.status == QuarantineStatus.SUCCESS]

        if not successful_actions:
            pytest.skip("No successful quarantine actions")

        manifest_path = create_manifest(successful_actions, temp_config.manifest_root)

        result = restore_from_manifest(manifest_path, config=temp_config, dry_run=False)

        assert result.files_restored == len(successful_actions)

        for action in successful_actions:
            assert Path(action.original_path).exists()

    def test_changed_file_is_refused_before_quarantine(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        group = [item for item in find_duplicate_groups(file_records) if item.size > 0][0]
        candidate = next(
            record for record in group.files if record.path != group.keeper_recommendation
        )
        Path(candidate.path).write_bytes(b"content changed after scan")

        actions = quarantine_group(group, config=temp_config, dry_run=False)

        changed_action = next(
            action for action in actions if action.original_path == candidate.path
        )
        assert changed_action.status == QuarantineStatus.FAILED
        assert Path(candidate.path).exists()

    def test_restore_never_overwrites_an_existing_destination(self, temp_config, duplicate_tree):
        _, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        group = [item for item in find_duplicate_groups(file_records) if item.size > 0][0]
        actions = quarantine_group(group, config=temp_config, dry_run=False)
        successful_actions = [
            action for action in actions if action.status == QuarantineStatus.SUCCESS
        ]
        manifest_path = create_manifest(successful_actions, temp_config.manifest_root)
        conflict_action = successful_actions[0]
        Path(conflict_action.original_path).write_text("do not overwrite me", encoding="utf-8")

        result = restore_from_manifest(manifest_path, config=temp_config, dry_run=False)

        assert result.conflicts_detected == 1
        assert (
            Path(conflict_action.original_path).read_text(encoding="utf-8") == "do not overwrite me"
        )
        assert Path(conflict_action.quarantine_path).exists()


class TestDatabasePersistence:
    def test_scan_saved_to_database(self, temp_config, duplicate_tree):
        db = Database(config=temp_config)

        scan_result, file_records = scan_with_hashing([str(duplicate_tree)], temp_config)
        groups = find_duplicate_groups(file_records)

        db.save_scan(scan_result)
        db.save_file_records(file_records)
        db.save_duplicate_groups(groups)

        saved_scans = db.get_scans()
        assert len(saved_scans) >= 1

        saved_groups = db.get_duplicate_groups_for_scan(scan_result.id)
        assert len(saved_groups) == len(groups)

    def test_database_roots_are_json_not_executable_code(self, temp_config, duplicate_tree):
        db = Database(config=temp_config)
        (
            scan_result,
            _,
        ) = scan_with_hashing([str(duplicate_tree)], temp_config)
        db.save_scan(scan_result)
        with db.connection() as connection:
            connection.execute(
                "UPDATE scans SET roots = ? WHERE id = ?", ("__import__('os')", scan_result.id)
            )
            connection.commit()

        restored = db.get_scan(scan_result.id)

        assert restored is not None
        assert restored.roots == []
