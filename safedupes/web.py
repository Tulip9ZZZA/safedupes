"""FastAPI routes for SafeDupes' localhost-only Archive Control Room."""

from pathlib import Path
from typing import Annotated, Any

from fastapi import Depends, FastAPI, Form, HTTPException, Request
from fastapi.responses import HTMLResponse, JSONResponse, Response
from fastapi.staticfiles import StaticFiles
from fastapi.templating import Jinja2Templates

from .config import Config, default_config
from .database import Database
from .grouping import calculate_recoverable_bytes, find_duplicate_groups, format_bytes
from .manifests import create_manifest
from .models import DuplicateGroup, QuarantineStatus
from .quarantine import quarantine_group
from .scanner import scan_with_hashing


def create_app(config: Config | None = None) -> FastAPI:
    """Create a SafeDupes interface that only uses the local Python services."""

    active_config = config or default_config
    active_config.ensure_directories()
    base_dir = Path(__file__).parent
    templates = Jinja2Templates(directory=str(base_dir / "templates"))
    app = FastAPI(
        title="SafeDupes", description="Reclaim storage without losing control", version="0.1.0"
    )
    app.mount("/static", StaticFiles(directory=str(base_dir / "static")), name="static")

    def get_db() -> Database:
        return Database(config=active_config)

    def find_group(db: Database, group_id: str) -> DuplicateGroup | None:
        for scan in db.get_scans(limit=100):
            for group in db.get_duplicate_groups_for_scan(scan.id):
                if group.id == group_id:
                    return group
        return None

    @app.get("/", response_class=HTMLResponse)
    async def dashboard(request: Request, db: Annotated[Database, Depends(get_db)]) -> Response:
        """Render scan status and recoverable-storage evidence."""

        scans = db.get_scans(limit=5)
        latest_scan = scans[0] if scans else None
        groups: list[Any] = db.get_duplicate_groups_for_scan(latest_scan.id) if latest_scan else []
        recoverable = sum(group.recoverable_bytes for group in groups)
        return templates.TemplateResponse(
            request,
            "dashboard.html",
            {
                "scans": scans,
                "latest_scan": latest_scan,
                "duplicate_groups": len(groups),
                "recoverable_bytes": recoverable,
                "recoverable_formatted": format_bytes(recoverable),
                "demo_mode": active_config.demo_mode,
            },
        )

    @app.get("/scan", response_class=HTMLResponse)
    async def scan_page(request: Request) -> Response:
        """Render the safe scan-start form."""

        return templates.TemplateResponse(
            request, "scan.html", {"demo_mode": active_config.demo_mode}
        )

    @app.post("/scan/start", response_class=JSONResponse)
    async def start_scan(
        paths: Annotated[str, Form(...)], db: Annotated[Database, Depends(get_db)]
    ) -> JSONResponse:
        """Scan only submitted local roots and persist the resulting evidence."""

        path_list = [line.strip() for line in paths.replace(",", "\n").splitlines() if line.strip()]
        if not path_list:
            return JSONResponse(
                {"success": False, "error": "Provide at least one directory."}, status_code=400
            )
        invalid = [path for path in path_list if not Path(path).is_dir()]
        if invalid:
            return JSONResponse(
                {"success": False, "error": f"Not a readable directory: {invalid[0]}"},
                status_code=400,
            )
        try:
            scan_result, records = scan_with_hashing(path_list, active_config)
            groups = find_duplicate_groups(records)
            scan_result.duplicate_groups = len(groups)
            scan_result.recoverable_bytes = calculate_recoverable_bytes(groups)
            db.save_scan(scan_result)
            db.save_file_records(records)
            db.save_duplicate_groups(groups)
        except (OSError, ValueError) as error:
            return JSONResponse({"success": False, "error": str(error)}, status_code=500)
        return JSONResponse(
            {
                "success": True,
                "scan_id": scan_result.id,
                "files_scanned": scan_result.files_scanned,
                "duplicate_groups": len(groups),
                "recoverable_bytes": scan_result.recoverable_bytes,
                "recoverable_formatted": format_bytes(scan_result.recoverable_bytes),
            }
        )

    @app.get("/groups", response_class=HTMLResponse)
    async def groups_page(
        request: Request,
        db: Annotated[Database, Depends(get_db)],
        scan_id: str | None = None,
    ) -> Response:
        """Render exact duplicate groups for one scan."""

        scan = db.get_scan(scan_id) if scan_id else next(iter(db.get_scans(limit=1)), None)
        if scan_id and scan is None:
            raise HTTPException(status_code=404, detail="Scan not found")
        groups = db.get_duplicate_groups_for_scan(scan.id) if scan else []
        return templates.TemplateResponse(
            request,
            "groups.html",
            {"groups": groups, "scan": scan, "demo_mode": active_config.demo_mode},
        )

    @app.get("/groups/{group_id}", response_class=HTMLResponse)
    async def group_detail(
        request: Request, group_id: str, db: Annotated[Database, Depends(get_db)]
    ) -> Response:
        """Render proof and keeper selection for a single duplicate group."""

        group = find_group(db, group_id)
        if group is None:
            raise HTTPException(status_code=404, detail="Group not found")
        return templates.TemplateResponse(
            request, "group_detail.html", {"group": group, "demo_mode": active_config.demo_mode}
        )

    @app.post("/groups/{group_id}/quarantine", response_class=JSONResponse)
    async def quarantine_group_endpoint(
        group_id: str,
        db: Annotated[Database, Depends(get_db)],
        keep_path: Annotated[str | None, Form()] = None,
        dry_run: Annotated[bool, Form()] = True,
        confirmation: Annotated[str | None, Form()] = None,
    ) -> JSONResponse:
        """Preview or quarantine reviewed copies after explicit group-ID confirmation."""

        group = find_group(db, group_id)
        if group is None:
            return JSONResponse({"success": False, "error": "Group not found"}, status_code=404)
        if not dry_run and confirmation != group_id:
            return JSONResponse(
                {
                    "success": False,
                    "error": "Enter the exact group ID to confirm a quarantine action.",
                },
                status_code=400,
            )
        actions = quarantine_group(group, keep_path, active_config, dry_run=dry_run)
        successful_actions = [item for item in actions if item.status == QuarantineStatus.SUCCESS]
        result: dict[str, Any] = {
            "success": True,
            "dry_run": dry_run,
            "successful": len(successful_actions),
            "failed": sum(item.status == QuarantineStatus.FAILED for item in actions),
            "actions": [
                {
                    "original_path": item.original_path,
                    "quarantine_path": item.quarantine_path,
                    "status": item.status.value,
                    "error_message": item.error_message,
                }
                for item in actions
            ],
        }
        if not dry_run and successful_actions:
            manifest_path = create_manifest(successful_actions, active_config.manifest_root)
            for item in successful_actions:
                db.save_quarantine_action(item)
            result["manifest_path"] = manifest_path
        return JSONResponse(result)

    @app.get("/quarantine", response_class=HTMLResponse)
    async def quarantine_page(
        request: Request, db: Annotated[Database, Depends(get_db)]
    ) -> Response:
        """Render local quarantine history."""

        return templates.TemplateResponse(
            request,
            "quarantine.html",
            {"actions": db.get_quarantine_actions(limit=50), "demo_mode": active_config.demo_mode},
        )

    @app.get("/restore", response_class=HTMLResponse)
    async def restore_page(request: Request, db: Annotated[Database, Depends(get_db)]) -> Response:
        """Render manifest-backed restore history."""

        return templates.TemplateResponse(
            request,
            "restore.html",
            {"restores": db.get_restore_actions(limit=50), "demo_mode": active_config.demo_mode},
        )

    @app.get("/api/health", response_class=JSONResponse)
    async def health_check() -> JSONResponse:
        """Return a no-secret health response for local smoke tests."""

        return JSONResponse({"status": "healthy", "version": "0.1.0"})

    return app
