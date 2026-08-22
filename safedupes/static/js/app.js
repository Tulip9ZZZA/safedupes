// SafeDupes - Minimal JavaScript for progressive enhancement

document.addEventListener('DOMContentLoaded', function() {
    // Add focus visible polyfill behavior if needed
    document.body.classList.add('js-enabled');

    // Auto-dismiss demo banner after 10 seconds
    const demoBanner = document.querySelector('.demo-banner');
    if (demoBanner) {
        setTimeout(() => {
            demoBanner.style.transition = 'opacity 0.3s ease';
            demoBanner.style.opacity = '0';
            setTimeout(() => demoBanner.remove(), 300);
        }, 10000);
    }

    // Confirm before destructive actions
    document.querySelectorAll('[data-confirm]').forEach(el => {
        el.addEventListener('click', function(e) {
            const message = this.getAttribute('data-confirm') || 'Are you sure?';
            if (!confirm(message)) {
                e.preventDefault();
            }
        });
    });

    // Copy to clipboard functionality
    document.querySelectorAll('[data-copy]').forEach(el => {
        el.addEventListener('click', async function() {
            const text = this.getAttribute('data-copy');
            try {
                await navigator.clipboard.writeText(text);
                const originalText = this.textContent;
                this.textContent = 'Copied!';
                setTimeout(() => this.textContent = originalText, 2000);
            } catch (err) {
                console.error('Failed to copy:', err);
            }
        });
    });
});

// Utility: Format bytes to human readable
function formatBytes(bytes) {
    if (bytes === 0) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
}

// Utility: Truncate path for display
function truncatePath(path, maxLength = 50) {
    if (path.length <= maxLength) return path;
    const keepStart = Math.floor(maxLength / 2) - 2;
    const keepEnd = Math.floor(maxLength / 2) - 2;
    return path.substring(0, keepStart) + '...' + path.substring(path.length - keepEnd);
}
