# Security Policy for SafeDupes

## Supported Versions

| Version | Supported          |
| ------- | ------------------ |
| 0.1.x   | :white_check_mark: |

## Reporting a Vulnerability

We take security issues seriously. If you discover a vulnerability, please report it privately before disclosing publicly.

### How to Report

**Do not file a public issue.** Before publishing this repository, configure a real private reporting address and replace the placeholder below:

1. Email: `security-contact-to-be-configured@example.invalid`
2. Include:
   - Description of the vulnerability
   - Steps to reproduce
   - Potential impact
   - Suggested fix (if any)
   - Your GitHub username (optional, for credit)

### What to Expect

The maintainers will acknowledge and investigate reports according to the published contact policy. Do not promise response times until a real maintainer process exists.

### Disclosure Policy

- We will notify you when the issue is resolved
- We request 90 days of exclusive remediation time before public disclosure
- We will credit you in the release notes (with your permission)

## Security Best Practices

### For Users

1. **Start with dry-run mode** — Always review what would happen before executing quarantine operations
2. **Maintain backups** — No tool is perfect; keep backups of important files
3. **Review recommendations** — The keeper selection algorithm uses sensible defaults but you know your files best
4. **Verify manifests** — Use `safedupes verify` periodically to ensure quarantined files remain intact
5. **Check permissions** — Only scan directories you own and control

### For Contributors

1. **Never hardcode secrets** — Use environment variables for optional integrations
2. **Validate all paths** — Treat filesystem paths as untrusted input
3. **Escape user content** — All user-visible paths must be escaped in templates
4. **No shell execution** — Never execute shell commands from user-provided values
5. **Localhost by default** — Web server binds to 127.0.0.1, not 0.0.0.0
6. **Fail safely** — Report specific errors and continue where safe; never silently skip critical failures

## Known Limitations

### Current Security Boundaries

- **Symlink handling**: Symlinks are not followed by default to prevent loops and unintended access
- **Protected paths**: SafeDupes scans only directories explicitly supplied by the user
- **Permission model**: Runs with current user permissions; cannot access files the user cannot read
- **Network isolation**: Core functionality works offline; no external API calls

### Threat Model

SafeDupes assumes:
- The local filesystem may contain malicious symlinks or specially crafted files
- User-provided paths should be validated and normalized
- The web interface should only be accessible locally unless explicitly configured otherwise

Not designed to protect against:
- Malicious users with physical access to the machine
- Root-level compromise
- Files that change between scan and quarantine (these are detected and refused)
- Existing restore destinations (these are reported as conflicts and never overwritten)

## Audit Trail

All executed quarantine operations create atomically written JSON manifests containing:
- Original file path
- Quarantine destination path
- File size and modification timestamp
- SHA-256 digest
- Scan ID reference
- Action timestamp

This enables forensic analysis if needed.

## Dependency Management

SafeDupes uses these key dependencies:

| Package | Purpose | Security Considerations |
|---------|---------|------------------------|
| typer | CLI framework | Input validation |
| fastapi | Web framework | Request sanitization |
| jinja2 | Template engine | Auto-escaping enabled |
| sqlite3 | Database | WAL mode, serialized writes |
| rich | Console output | No external rendering |

Keep dependencies updated via `pip install --upgrade -e ".[dev]"`.

## Changelog

### v0.1.0 (Current)

- Initial release with basic security model
- Path validation and normalization
- Manifest-based audit trail
- Localhost-only web server by default
