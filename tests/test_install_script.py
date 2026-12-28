"""Slice 4B release installer, packaging, docs and trust-boundary contracts.

These are deterministic offline contracts (no network calls): installer tests stage
local tar.gz archives + SHA256SUMS under a TemporaryDirectory and invoke the real
POSIX `scripts/install.sh`.
"""

import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import threading
import unittest

try:
    import yaml  # type: ignore
except ImportError:  # pragma: no cover - optional in minimal Python envs
    yaml = None

ROOT = Path(__file__).resolve().parents[1]
INSTALL_SH = ROOT / "scripts/install.sh"
INSTALL_PS1 = ROOT / "scripts/install.ps1"
UPDATE_SH = ROOT / "scripts/update.sh"
UNINSTALL_SH = ROOT / "scripts/uninstall.sh"
RELEASE_YML = ROOT / ".github/workflows/release.yml"
HOMEBREW_TEMPLATE = ROOT / "packaging/homebrew/orbit.rb.template"
CHANGELOG = ROOT / "CHANGELOG.md"
SECURITY = ROOT / "SECURITY.md"

TARGET = "x86_64-unknown-linux-musl"


def _make_tarball_archive(staging: Path, asset_name: str, binary_bytes: bytes) -> str:
    """Create `<staging>/<asset_name>` containing an `orbit` binary; return archive sha256."""
    archive_path = staging / asset_name
    with tarfile.open(archive_path, "w:gz") as archive:
        info = tarfile.TarInfo("orbit")
        info.size = len(binary_bytes)
        info.mode = 0o755
        info.mtime = 1_700_000_000
        archive.addfile(info, io.BytesIO(binary_bytes))
    return hashlib.sha256(archive_path.read_bytes()).hexdigest()


def _write_sums(staging: Path, lines: list[str]) -> Path:
    path = staging / "SHA256SUMS"
    path.write_text("".join(f"{line}\n" for line in lines), encoding="utf-8")
    return path


class InstallScriptTests(unittest.TestCase):
    def _run_install(self, args, *, tmpdir: Path, check=False):
        env = os.environ.copy()
        env["TMPDIR"] = str(tmpdir)
        return subprocess.run(
            ["sh", str(INSTALL_SH), *args],
            cwd=str(ROOT),
            env=env,
            capture_output=True,
            text=True,
            check=check,
        )

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_posix_syntax_executable_and_help(self):
        self.assertTrue(INSTALL_SH.is_file(), "scripts/install.sh missing")
        self.assertTrue(
            os.access(INSTALL_SH, os.X_OK),
            "scripts/install.sh must be executable (0755)",
        )
        self.assertEqual(
            INSTALL_SH.read_text(encoding="utf-8").splitlines()[0],
            "#!/bin/sh",
        )
        syntax = subprocess.run(
            ["sh", "-n", str(INSTALL_SH)],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
        )
        self.assertEqual(syntax.returncode, 0, syntax.stderr)
        self.assertEqual(syntax.stderr, "")

        help_out = subprocess.run(
            ["sh", str(INSTALL_SH), "--help"],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
        )
        self.assertEqual(help_out.returncode, 0, help_out.stderr)
        self.assertIn("Orbit CLI installer", help_out.stdout)
        for flag in (
            "--version",
            "--prefix",
            "--source-dir",
            "--target",
            "--dry-run",
            "--no-setup",
            "--yes",
        ):
            self.assertIn(flag, help_out.stdout)

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_dry_run_writes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            payload = b"#!/bin/sh\necho staged-orbit-v0.3.0\n"
            asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            archive_sha = _make_tarball_archive(staging, asset, payload)
            _write_sums(staging, [f"{archive_sha}  {asset}"])

            result = self._run_install(
                [
                    "--version",
                    "v0.3.0",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--dry-run",
                    "--no-setup",
                ],
                tmpdir=tmp,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Orbit installer (dry-run)", result.stdout)
            self.assertIn(f"target:   {TARGET}", result.stdout)
            self.assertIn(
                f"archive:  file://{staging / asset}",
                result.stdout,
            )
            self.assertIn(f"sums:     file://{staging / 'SHA256SUMS'}", result.stdout)
            self.assertIn(f"dest:     {prefix / 'orbit'}", result.stdout)
            self.assertFalse(prefix.exists(), "dry-run must not create prefix or binary")
            self.assertFalse((prefix / "orbit").exists())
            self.assertEqual(list(tmp.glob("orbit-install.*")), [])
            self.assertEqual((staging / asset).read_bytes()[:2], b"\x1f\x8b")
            self.assertTrue((staging / "SHA256SUMS").is_file())

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_valid_archive_installs_executable_matching_staged_bytes(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            payload = b"#!/bin/sh\nprintf 'staged-orbit-payload-v0.3.0\\n'\n"
            asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            archive_sha = _make_tarball_archive(staging, asset, payload)
            _write_sums(
                staging,
                [
                    f"{'0' * 64}  orbit-v0.3.0-aarch64-unknown-linux-musl.tar.gz",
                    f"{archive_sha}  {asset}",
                ],
            )

            result = self._run_install(
                [
                    "--version",
                    "v0.3.0",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--no-setup",
                ],
                tmpdir=tmp,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(
                f"Installed orbit ({TARGET}, sha256={archive_sha})",
                result.stdout,
            )
            dest = prefix / "orbit"
            self.assertTrue(dest.is_file(), "installed orbit binary missing")
            self.assertEqual(dest.read_bytes(), payload)
            self.assertTrue(os.access(dest, os.X_OK), "installed orbit must be executable")
            self.assertEqual(
                sorted(p.name for p in prefix.iterdir()),
                ["orbit"],
                "installer must not leave staging temp files in prefix",
            )
            self.assertEqual(list(tmp.glob("orbit-install.*")), [])
            self.assertNotIn("Next step:", result.stdout)

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_source_dir_latest_selects_newest_archive(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            old_payload = b"#!/bin/sh\necho old-v0.2.0\n"
            new_payload = b"#!/bin/sh\necho new-v0.3.0\n"
            old_asset = f"orbit-v0.2.0-{TARGET}.tar.gz"
            new_asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            old_sha = _make_tarball_archive(staging, old_asset, old_payload)
            new_sha = _make_tarball_archive(staging, new_asset, new_payload)
            _write_sums(
                staging,
                [
                    f"{old_sha}  {old_asset}",
                    f"{new_sha}  {new_asset}",
                ],
            )
            result = self._run_install(
                [
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--no-setup",
                ],
                tmpdir=tmp,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(f"sha256={new_sha}", result.stdout)
            self.assertEqual((prefix / "orbit").read_bytes(), new_payload)

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_tampered_checksum_fails_closed_exit3_preserving_binary(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            prefix.mkdir()
            existing_binary = prefix / "orbit"
            existing_bytes = b"#!/bin/sh\necho existing-orbit-v0.2.0\n"
            existing_binary.write_bytes(existing_bytes)
            existing_binary.chmod(0o755)
            keep_file = prefix / "keep.txt"
            keep_file.write_text("unrelated file", encoding="utf-8")

            payload = b"#!/bin/sh\necho tampered-orbit-v0.3.0\n"
            asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            archive_sha = _make_tarball_archive(staging, asset, payload)
            wrong_sha = ("0" if archive_sha[0] != "0" else "1") + archive_sha[1:]
            self.assertNotEqual(wrong_sha, archive_sha)
            _write_sums(staging, [f"{wrong_sha}  {asset}"])

            result = self._run_install(
                [
                    "--version",
                    "v0.3.0",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--no-setup",
                ],
                tmpdir=tmp,
            )
            self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
            self.assertIn("checksum mismatch", result.stderr.lower())
            self.assertIn(asset, result.stderr)
            self.assertEqual(existing_binary.read_bytes(), existing_bytes)
            self.assertTrue(os.access(existing_binary, os.X_OK))
            self.assertEqual(keep_file.read_text(encoding="utf-8"), "unrelated file")
            self.assertEqual(list(tmp.glob("orbit-install.*")), [])

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh E2E")
    def test_install_sh_missing_checksum_entry_fails_closed_exit3(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            prefix.mkdir()
            existing_binary = prefix / "orbit"
            existing_bytes = b"existing-orbit-stays-put"
            existing_binary.write_bytes(existing_bytes)
            existing_binary.chmod(0o755)

            payload = b"#!/bin/sh\necho new-orbit\n"
            asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            _make_tarball_archive(staging, asset, payload)
            other_sha = hashlib.sha256(b"other").hexdigest()
            _write_sums(staging, [f"{other_sha}  orbit-v0.3.0-aarch64-apple-darwin.tar.gz"])

            result = self._run_install(
                [
                    "--version",
                    "v0.3.0",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--no-setup",
                ],
                tmpdir=tmp,
            )
            self.assertEqual(result.returncode, 3, result.stdout + result.stderr)
            self.assertIn("missing checksum entry", result.stderr.lower())
            self.assertIn(asset, result.stderr)
            self.assertEqual(existing_binary.read_bytes(), existing_bytes)
            self.assertEqual(list(tmp.glob("orbit-install.*")), [])

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh existing-install scan")
    def test_install_sh_skips_reinstall_when_same_version_installed_unless_force(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            cfg = tmp / "config"
            prefix.mkdir()
            cfg.mkdir()
            existing_bin = prefix / "orbit"
            existing_bytes = b"#!/bin/sh\necho 'orbit 0.3.2'\n"
            existing_bin.write_bytes(existing_bytes)
            existing_bin.chmod(0o755)
            (cfg / "settings.json").write_text('{"orbit_version":"0.3.2"}\n', encoding="utf-8")

            new_payload = b"#!/bin/sh\necho 'orbit 0.3.2 forced'\n"
            asset = f"orbit-v0.3.2-{TARGET}.tar.gz"
            archive_sha = _make_tarball_archive(staging, asset, new_payload)
            _write_sums(staging, [f"{archive_sha}  {asset}"])

            env = os.environ.copy()
            env["TMPDIR"] = str(tmp)
            env["ORBIT_CONFIG_DIR"] = str(cfg)
            skipped = subprocess.run(
                [
                    "sh",
                    str(INSTALL_SH),
                    "--version",
                    "v0.3.2",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                ],
                cwd=str(ROOT),
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(skipped.returncode, 0, skipped.stderr)
            self.assertIn("already installed", skipped.stdout)
            self.assertIn("Global setup already exists", skipped.stdout)
            self.assertEqual(existing_bin.read_bytes(), existing_bytes)

            forced = subprocess.run(
                [
                    "sh",
                    str(INSTALL_SH),
                    "--version",
                    "v0.3.2",
                    "--target",
                    TARGET,
                    "--source-dir",
                    str(staging),
                    "--prefix",
                    str(prefix),
                    "--no-setup",
                    "--force",
                ],
                cwd=str(ROOT),
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(forced.returncode, 0, forced.stderr)
            self.assertEqual(existing_bin.read_bytes(), new_payload)

    @unittest.skipUnless(os.name == "posix", "POSIX update.sh & uninstall.sh E2E")
    def test_update_and_uninstall_sh_syntax_help_and_safe_fallback(self):
        for script in (UPDATE_SH, UNINSTALL_SH):
            self.assertTrue(script.is_file(), f"missing {script}")
            self.assertTrue(os.access(script, os.X_OK), f"{script} must be executable")
            syn = subprocess.run(["sh", "-n", str(script)], capture_output=True, text=True)
            self.assertEqual(syn.returncode, 0, syn.stderr)
            hlp = subprocess.run(["sh", str(script), "--help"], capture_output=True, text=True)
            self.assertEqual(hlp.returncode, 0, hlp.stderr)

        # Fallback shell uninstall (when binary is missing/non-orbit) preserves user AGENTS prose & config dir unless --purge.
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            home = tmp / "home"
            prefix = home / ".local/bin"
            cfg = home / ".config/orbit"
            cache = home / ".cache/orbit"
            prefix.mkdir(parents=True)
            (cfg / "share").mkdir(parents=True)
            cache.mkdir(parents=True)
            (home / ".agents/skills/bind-role").mkdir(parents=True)
            (home / ".agents/skills/user-custom").mkdir(parents=True)
            (prefix / "orbit").write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            (cfg / "settings.json").write_text("{}\n", encoding="utf-8")
            (home / ".agents/AGENTS.md").write_text(
                "# User Header\n\n<!-- orbit:global-router:start -->\norbit router\n<!-- orbit:global-router:end -->\n",
                encoding="utf-8",
            )
            env = {
                "PATH": "/usr/bin:/bin",
                "HOME": str(home),
                "ORBIT_PREFIX": str(prefix),
                "ORBIT_CONFIG_DIR": str(cfg),
                "ORBIT_CACHE_DIR": str(cache),
            }
            dry = subprocess.run(
                ["sh", str(UNINSTALL_SH), "--dry-run"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(dry.returncode, 0, dry.stderr)
            self.assertTrue((prefix / "orbit").exists())

            applied = subprocess.run(
                ["sh", str(UNINSTALL_SH), "--yes"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(applied.returncode, 0, applied.stderr)
            self.assertFalse((prefix / "orbit").exists())
            self.assertFalse((home / ".agents/skills/bind-role").exists())
            self.assertTrue((home / ".agents/skills/user-custom").is_dir())
            self.assertTrue((cfg / "settings.json").is_file(), "default uninstall preserves settings.json")
            self.assertFalse((cfg / "share").exists())
            agents_text = (home / ".agents/AGENTS.md").read_text(encoding="utf-8")
            self.assertIn("# User Header", agents_text)
            self.assertNotIn("orbit:global-router:start", agents_text)

            purged = subprocess.run(
                ["sh", str(UNINSTALL_SH), "--yes", "--purge"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(purged.returncode, 0, purged.stderr)
            self.assertFalse(cfg.exists())

    @unittest.skipUnless(os.name == "posix", "POSIX update.sh refresh & up-to-date E2E")
    def test_update_sh_refreshes_skills_via_new_binary_and_short_circuits_when_up_to_date(self):
        hlp = subprocess.run(["sh", str(UPDATE_SH), "--help"], capture_output=True, text=True)
        self.assertEqual(hlp.returncode, 0, hlp.stderr)
        self.assertIn("--force", hlp.stdout)

        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            home = tmp / "home"
            prefix = home / ".local/bin"
            cfg = home / ".config/orbit"
            prefix.mkdir(parents=True)
            cfg.mkdir(parents=True)
            (cfg / "settings.json").write_text('{"orbit_version":"0.3.3"}\n', encoding="utf-8")
            log_file = tmp / "invocations.log"
            bin_path = prefix / "orbit"

            # Mock v0.3.3 binary: `update` atomically replaces itself with a mock v0.3.4 binary
            # whose `install --global --refresh` records that the NEW binary handled skill refresh.
            mock_v033 = f"""#!/bin/sh
set -eu
echo "v0.3.3 $*" >> "{log_file}"
case "${{1:-}}" in
  --version)
    echo "orbit 0.3.3"
    exit 0
    ;;
  update)
    if [ "${{2:-}}" = "--help" ]; then
      echo "usage: orbit update"
      exit 0
    fi
    for arg in "$@"; do
      if [ "$arg" = "--dry-run" ]; then
        echo "Orbit update (dry-run): 0.3.3 -> 0.3.4"
        exit 0
      fi
    done
    cat > "{bin_path}.new" <<'EOFNEW'
#!/bin/sh
set -eu
echo "v0.3.4 $*" >> "{log_file}"
case "${{1:-}}" in
  --version)
    echo "orbit 0.3.4"
    exit 0
    ;;
  install)
    printf '{{"skills":["create-task","bind-task","fork-task","task-cleaner"]}}\\n'
    exit 0
    ;;
  update)
    echo "Orbit update (applied): 0.3.4 -> 0.3.4"
    exit 0
    ;;
esac
EOFNEW
    chmod 0755 "{bin_path}.new"
    mv -f "{bin_path}.new" "{bin_path}"
    echo "Orbit update (applied): 0.3.3 -> 0.3.4"
    exit 0
    ;;
esac
"""
            bin_path.write_text(mock_v033, encoding="utf-8")
            bin_path.chmod(0o755)

            env = {
                "PATH": "/usr/bin:/bin",
                "HOME": str(home),
                "ORBIT_PREFIX": str(prefix),
                "ORBIT_CONFIG_DIR": str(cfg),
            }

            # 1. --dry-run must NOT call refresh or mutate binary.
            dry = subprocess.run(
                ["sh", str(UPDATE_SH), "--version", "v0.3.4", "--dry-run"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(dry.returncode, 0, dry.stderr)
            self.assertIn("dry-run", dry.stdout)
            self.assertNotIn("install --global --refresh", log_file.read_text(encoding="utf-8"))

            # 2. --yes upgrades 0.3.3 -> 0.3.4 and invokes the NEW 0.3.4 binary's --refresh.
            applied = subprocess.run(
                ["sh", str(UPDATE_SH), "--version", "v0.3.4", "--yes"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(applied.returncode, 0, applied.stderr)
            self.assertIn("Refreshed global skills & templates using orbit 0.3.4", applied.stdout)
            invocations = log_file.read_text(encoding="utf-8")
            self.assertIn("v0.3.4 install --global --refresh", invocations)

            # 3. Re-running without --force short-circuits as already up to date (no update call).
            log_before_noop = invocations
            noop = subprocess.run(
                ["sh", str(UPDATE_SH), "--version", "v0.3.4", "--yes"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(noop.returncode, 0, noop.stderr)
            self.assertIn("already up to date (v0.3.4)", noop.stdout)
            self.assertNotIn("v0.3.4 update", log_file.read_text(encoding="utf-8")[len(log_before_noop):])

            # 4. --force overrides short-circuit and runs update + refresh.
            forced = subprocess.run(
                ["sh", str(UPDATE_SH), "--version", "v0.3.4", "--yes", "--force"],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(forced.returncode, 0, forced.stderr)
            tail = log_file.read_text(encoding="utf-8")[len(log_before_noop):]
            self.assertIn("v0.3.4 update", tail)
            self.assertIn("v0.3.4 install --global --refresh", tail)


class ReleaseContractTests(unittest.TestCase):
    def test_release_workflow_yaml_triggers_five_targets_and_assets(self):
        self.assertTrue(RELEASE_YML.is_file())
        text = RELEASE_YML.read_text(encoding="utf-8")
        for required in (
            "name: Release",
            "workflow_dispatch",
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-pc-windows-msvc",
            "musl-tools",
            "+crt-static",
            "cargo build --release --locked --target",
            "SHA256SUMS",
            "LC_ALL=C sha256sum",
            "packaging/homebrew/orbit.rb.template",
            "CHANGELOG.md",
            "dist/install.sh",
            "dist/install.ps1",
            "ORBIT_VERSION:-${TAG}",
            "softprops/action-gh-release@v2",
        ):
            self.assertIn(required, text)

        if yaml is not None:
            workflow = yaml.safe_load(text)
            self.assertIsInstance(workflow, dict)
            triggers = workflow.get("on", workflow.get(True))
            self.assertIsInstance(triggers, dict)
            self.assertIn("push", triggers)
            self.assertIn("v*", triggers["push"].get("tags", []))
            self.assertIn("workflow_dispatch", triggers)
            jobs = workflow.get("jobs")
            self.assertIsInstance(jobs, dict)
            self.assertIn("build", jobs)
            self.assertIn("release", jobs)
            build = jobs["build"]
            self.assertIn("matrix", build.get("strategy", {}))
            matrix = build["strategy"]["matrix"]["include"]
            targets = {row["target"]: row for row in matrix}
            self.assertEqual(
                set(targets),
                {
                    "x86_64-unknown-linux-musl",
                    "aarch64-unknown-linux-musl",
                    "aarch64-apple-darwin",
                    "x86_64-apple-darwin",
                    "x86_64-pc-windows-msvc",
                },
            )
            self.assertEqual(targets["x86_64-pc-windows-msvc"]["archive"], "zip")
            self.assertEqual(targets["x86_64-pc-windows-msvc"]["bin"], "orbit.exe")
            for target, row in targets.items():
                if target != "x86_64-pc-windows-msvc":
                    self.assertEqual(row["archive"], "tar.gz", target)
                    self.assertEqual(row["bin"], "orbit", target)
            build_steps = build.get("steps", [])
            build_text = "\n".join(str(step) for step in build_steps)
            self.assertIn("cargo build --release --locked --target", build_text)
            self.assertIn("tar -C", build_text)
            self.assertIn("Compress-Archive", build_text)
            self.assertTrue(
                any(
                    str(step.get("uses", "")).startswith("actions/upload-artifact@")
                    for step in build_steps
                )
            )
            release = jobs["release"]
            self.assertEqual(release.get("needs"), "build")
            release_steps = release.get("steps", [])
            release_text = "\n".join(str(step) for step in release_steps)
            self.assertIn("sha256sum", release_text)
            self.assertIn("orbit.rb.template", release_text)
            self.assertIn("CHANGELOG.md", release_text)
            self.assertTrue(
                any(
                    str(step.get("uses", "")).startswith("softprops/action-gh-release@")
                    for step in release_steps
                )
            )
            self.assertEqual(
                release.get("permissions", {}).get("contents"),
                "write",
            )

    def test_homebrew_formula_template_contract(self):
        self.assertTrue(HOMEBREW_TEMPLATE.is_file())
        template = HOMEBREW_TEMPLATE.read_text(encoding="utf-8")
        for required in (
            "class Orbit < Formula",
            'license "',
            'version "@VERSION@"',
            'bin.install "orbit"',
            "test do",
            "orbit --version",
            "orbit install --global",
            "orbit init",
            "orbit-@TAG@-aarch64-apple-darwin.tar.gz",
            "orbit-@TAG@-x86_64-apple-darwin.tar.gz",
            "orbit-@TAG@-aarch64-unknown-linux-musl.tar.gz",
            "orbit-@TAG@-x86_64-unknown-linux-musl.tar.gz",
        ):
            self.assertIn(required, template)
        for placeholder in (
            "@VERSION@",
            "@TAG@",
            "@SHA256_DARWIN_ARM64@",
            "@SHA256_DARWIN_X86_64@",
            "@SHA256_LINUX_ARM64@",
            "@SHA256_LINUX_X86_64@",
        ):
            self.assertIn(placeholder, template)
        self.assertEqual(template.count("@SHA256_"), 4)

    def test_windows_installer_checksum_and_options_contract(self):
        self.assertTrue(INSTALL_PS1.is_file())
        script = INSTALL_PS1.read_text(encoding="utf-8")
        lower = script.lower()
        for required in (
            '$ErrorActionPreference = "Stop"',
            "[string]$Version",
            "[string]$Prefix",
            "[string]$SourceDir",
            "[switch]$DryRun",
            "[switch]$NoSetup",
            "[switch]$Yes",
            'x86_64-pc-windows-msvc',
            "orbit-$Version-$Target.zip",
            "SHA256SUMS",
            "Get-FileHash",
            "-Algorithm SHA256",
            "Checksum mismatch",
            "Missing checksum entry",
            "Expand-Archive",
            "orbit.exe",
            "Invoke-WebRequest",
            "Invoke-OrbitWebRequest",
            "ORBIT_DOWNLOAD_BASE",
            "TimeoutSec",
            "-NoSetup",
        ):
            self.assertIn(required, script)
        self.assertIn("exit 3", lower)
        self.assertGreaterEqual(lower.count("exit 3"), 2)

    def test_changelog_contract(self):
        self.assertTrue(CHANGELOG.is_file())
        text = CHANGELOG.read_text(encoding="utf-8")
        self.assertTrue(text.startswith("# Changelog"))
        self.assertIn("Keep a Changelog", text)
        self.assertIn("## [0.3.0", text)
        self.assertIn("## [0.2.0] - 2026-12-21", text)
        self.assertIn("### Added", text)
        self.assertIn("### Deprecated", text)
        for required in (
            "ui/orbit-ui",
            "v0.4",
            ".github/workflows/release.yml",
            "scripts/install.sh",
            "scripts/install.ps1",
            "SHA256SUMS",
            "orbit install --global",
            "orbit init",
            "orbit update",
            "trust.json",
        ):
            self.assertIn(required, text)
        # Release headings must stay in newest-first order for orbit update deltas.
        headings = [
            line
            for line in text.splitlines()
            if line.startswith("## [")
        ]
        self.assertGreaterEqual(len(headings), 2)
        cargo_text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        ver_match = re.search(
            r'^\[workspace\.package\]\s*(?:.*\n)*?version\s*=\s*"([^"]+)"',
            cargo_text,
            re.MULTILINE,
        )
        self.assertIsNotNone(ver_match, "could not find [workspace.package] version in Cargo.toml")
        versioned = [line for line in headings if not line.startswith("## [Unreleased]")]
        self.assertTrue(versioned, "changelog must contain a versioned release heading")
        self.assertIn(ver_match.group(1), versioned[0])
        self.assertIn("0.2.0", headings[-1])

    def test_security_trust_boundary_contract(self):
        self.assertTrue(SECURITY.is_file())
        text = SECURITY.read_text(encoding="utf-8")
        self.assertLessEqual(
            len(text.splitlines()),
            80,
            "SECURITY.md line budget exceeded",
        )
        lower = text.lower()
        for required in (
            "trust.json",
            "not an os kernel sandbox",
            "input-loading",
            "always-on",
            "orbitd",
            ".orbit/hooks/*",
            "remote authority handshakes",
            "works without trust",
            "requires explicit trust",
            "exit 2",
            "untrusted_project",
            "sha256sums",
            "exit 3",
            "checksum_mismatch",
            "orbit trust add",
            "orbit guide trust",
            "orbit update --dry-run",
            "--apply",
        ):
            self.assertIn(required, lower)
        # Reporting + local-first threat-model sections remain present.
        for required in ("Reporting a vulnerability", "Local-first threat model", "Trust boundary"):
            self.assertIn(required, text)

    def test_docs_and_cli_lifecycle_alignment(self):
        self.assertFalse((ROOT / "ui/orbit-ui").exists(), "legacy ui/orbit-ui should be removed")
        self.assertFalse((ROOT / "skills/update-orbit").exists(), "legacy update-orbit skill should be removed")

        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        self.assertLessEqual(len(readme.splitlines()), 185)
        for required in (
            "CHANGELOG.md",
            "SECURITY.md",
            "orbit install --global",
            "orbit init",
            "orbit tui",
        ):
            self.assertIn(required, readme)

        zh = (ROOT / "README.zh-CN.md").read_text(encoding="utf-8")
        for required in (
            "CHANGELOG.md",
            "SECURITY.md",
            "orbit install --global",
            "orbit init",
            "orbit tui",
        ):
            self.assertIn(required, zh)

        install = (ROOT / "INSTALL.md").read_text(encoding="utf-8")
        for required in (
            "scripts/install.sh",
            "scripts/install.ps1",
            "releases/latest/download/install.sh",
            "--retry 3",
            "ORBIT_DOWNLOAD_BASE",
            "api.github.com/repos/orbit-harness/orbit/contents/scripts/install.sh",
            "cargo binstall orbit-cli",
            "orbit install --global",
            "orbit init",
            "orbit update --dry-run",
            "orbit update --apply",
            "orbit guide trust",
            "trust.json",
            "not an OS kernel sandbox",
        ):
            self.assertIn(required, install)

        self.assertNotIn("brew install orbit-harness/tap/orbit", install)
        for path in (
            ROOT / "README.md",
            ROOT / "README.zh-CN.md",
            ROOT / "QUICKSTART.md",
            ROOT / "QUICKSTART.zh-CN.md",
            ROOT / "docs/getting-started/install.md",
            ROOT / "docs/getting-started/install.zh.md",
        ):
            text = path.read_text(encoding="utf-8")
            self.assertIn("releases/latest/download/install.sh", text, path)
            self.assertIn("--retry 3", text, path)
            self.assertIn(
                "raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh",
                text,
                path,
            )

        # Smoke check `sh` is available for installer docs on POSIX CI.
        if os.name == "posix":
            self.assertIsNotNone(shutil.which("sh"))


class InstallerDownloadResilienceTests(unittest.TestCase):
    def test_install_sh_declares_retry_timeout_and_mirror_override(self):
        text = INSTALL_SH.read_text(encoding="utf-8")
        for required in (
            "ORBIT_DOWNLOAD_BASE",
            "--retry",
            "--connect-timeout",
            "orbit_curl",
            "SHA256SUMS",
        ):
            self.assertIn(required, text)
        update = UPDATE_SH.read_text(encoding="utf-8")
        for required in (
            "releases/latest/download/install.sh",
            "raw.githubusercontent.com/${REPO}/main/scripts/install.sh",
            "Accept: application/vnd.github.raw",
            "--retry",
            "--connect-timeout",
        ):
            self.assertIn(required, update)
        cli = (ROOT / "crates/orbit-cli/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("fn curl_retry_args()", cli)
        self.assertIn("ORBIT_DOWNLOAD_BASE", cli)
        self.assertIn("--connect-timeout", cli)

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh download E2E")
    def test_install_sh_dry_run_honors_download_base_override(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            env = os.environ.copy()
            env["TMPDIR"] = str(tmp)
            env["ORBIT_DOWNLOAD_BASE"] = "https://mirror.example/orbit/"
            result = subprocess.run(
                [
                    "sh",
                    str(INSTALL_SH),
                    "--version",
                    "v0.3.0",
                    "--target",
                    TARGET,
                    "--prefix",
                    str(tmp / "prefix"),
                    "--dry-run",
                    "--no-setup",
                ],
                cwd=str(ROOT),
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(
                "archive:  https://mirror.example/orbit/v0.3.0/orbit-v0.3.0-" + TARGET + ".tar.gz",
                result.stdout,
            )
            self.assertIn("sums:     https://mirror.example/orbit/v0.3.0/SHA256SUMS", result.stdout)

    @unittest.skipUnless(os.name == "posix", "POSIX install.sh retry E2E")
    def test_install_sh_retries_transient_http_failures_and_keeps_checksum_mandatory(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            staging = tmp / "staging"
            staging.mkdir()
            prefix = tmp / "prefix"
            payload = b"#!/bin/sh\necho retry-orbit-v0.3.0\n"
            asset = f"orbit-v0.3.0-{TARGET}.tar.gz"
            archive_sha = _make_tarball_archive(staging, asset, payload)
            _write_sums(staging, [f"{archive_sha}  {asset}"])
            archive_bytes = (staging / asset).read_bytes()
            sums_bytes = (staging / "SHA256SUMS").read_bytes()

            class Handler(BaseHTTPRequestHandler):
                hits = {"archive": 0, "sums": 0}

                def log_message(self, format, *args):  # noqa: A003
                    return

                def do_GET(self):  # noqa: N802
                    if self.path.endswith("/" + asset):
                        Handler.hits["archive"] += 1
                        if Handler.hits["archive"] < 3:
                            self.send_error(503, "temporary unavailable")
                            return
                        body = archive_bytes
                    elif self.path.endswith("/SHA256SUMS"):
                        Handler.hits["sums"] += 1
                        body = sums_bytes
                    else:
                        self.send_error(404, "missing")
                        return
                    self.send_response(200)
                    self.send_header("Content-Type", "application/octet-stream")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)

            server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                host, port = server.server_address[:2]
                env = os.environ.copy()
                env["TMPDIR"] = str(tmp)
                env["ORBIT_DOWNLOAD_BASE"] = f"http://{host}:{port}"
                env["ORBIT_CURL_RETRY"] = "3"
                result = subprocess.run(
                    [
                        "sh",
                        str(INSTALL_SH),
                        "--version",
                        "v0.3.0",
                        "--target",
                        TARGET,
                        "--prefix",
                        str(prefix),
                        "--no-setup",
                    ],
                    cwd=str(ROOT),
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertGreaterEqual(Handler.hits["archive"], 3)
                self.assertEqual((prefix / "orbit").read_bytes(), payload)

                Handler.hits = {"archive": 0, "sums": 0}
                sums_bytes = b"deadbeef  other.tar.gz\n"
                tampered = subprocess.run(
                    [
                        "sh",
                        str(INSTALL_SH),
                        "--version",
                        "v0.3.0",
                        "--target",
                        TARGET,
                        "--prefix",
                        str(prefix),
                        "--no-setup",
                        "--force",
                    ],
                    cwd=str(ROOT),
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(tampered.returncode, 3, tampered.stdout + tampered.stderr)
                self.assertIn("missing checksum entry", tampered.stderr.lower())
                self.assertEqual((prefix / "orbit").read_bytes(), payload)
            finally:
                server.shutdown()
                server.server_close()

    @unittest.skipUnless(os.name == "posix", "POSIX update.sh installer fallback")
    def test_update_sh_fallback_tries_release_asset_then_raw_then_contents_api(self):
        with tempfile.TemporaryDirectory() as tmp_raw:
            tmp = Path(tmp_raw)
            bindir = tmp / "bin"
            bindir.mkdir()
            log = tmp / "curl.log"
            fake_curl = bindir / "curl"
            fake_curl.write_text(
                f"""#!/bin/sh
set -eu
out=""
url=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then
    out="$arg"
  fi
  case "$arg" in
    http*) url="$arg" ;;
  esac
  prev="$arg"
done
printf '%s\\n' "$url" >> "{log}"
case "$url" in
  *releases/latest/download/install.sh)
    exit 22
    ;;
  *raw.githubusercontent.com/*/main/scripts/install.sh)
    printf '%s\\n' '#!/bin/sh' 'echo fallback-install "$@"' > "$out"
    exit 0
    ;;
esac
exit 22
""",
                encoding="utf-8",
            )
            fake_curl.chmod(0o755)
            script_dir = tmp / "scripts"
            script_dir.mkdir()
            copied = script_dir / "update.sh"
            shutil.copy(UPDATE_SH, copied)
            copied.chmod(0o755)
            env = {
                "PATH": f"{bindir}:/usr/bin:/bin",
                "HOME": str(tmp / "home"),
                "ORBIT_PREFIX": str(tmp / "missing-prefix"),
                "TMPDIR": str(tmp),
            }
            result = subprocess.run(
                ["sh", str(copied), "--version", "v0.3.0", "--yes"],
                cwd=str(tmp),
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("fallback-install --version v0.3.0", result.stdout)
            urls = log.read_text(encoding="utf-8")
            self.assertIn("releases/latest/download/install.sh", urls)
            self.assertIn("raw.githubusercontent.com/orbit-harness/orbit/main/scripts/install.sh", urls)
            self.assertNotIn("api.github.com/repos/orbit-harness/orbit/contents/scripts/install.sh", urls)


if __name__ == "__main__":
    unittest.main()
