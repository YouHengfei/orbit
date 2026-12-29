"""Layer-0 Python coord.py parity tests for dynamic roles and `<role>:<slot>` seat keys."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / "orbit/tools/coord.py"
SHARED_TEMPLATE = ROOT / "orbit/templates/SHARED.template.md"
INDEX_TEMPLATE = ROOT / "orbit/templates/ORBIT.template.md"
spec = importlib.util.spec_from_file_location("coord_role_parity", HELPER)
coord = importlib.util.module_from_spec(spec)
spec.loader.exec_module(coord)


@unittest.skipUnless(os.name == "posix", "local POSIX locking implementation")
class RoleRegistryParityTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="orbit-role-parity-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.store = coord.Store(self.root)
        self.store.update(coord.SHARED, "missing", SHARED_TEMPLATE.read_text())
        self.store.update("ORBIT.md", "missing", INDEX_TEMPLATE.read_text())
        init = self.cli(
            "init-task", "--task", "dyn_roles", "--goal", "Dynamic role parity",
            "--planner", "planner/p1",
        )
        self.assertEqual(init.returncode, 0, init.stderr)

    def cli(self, *args, content=None):
        return subprocess.run(
            [sys.executable, str(HELPER), "--root", str(self.root), *args],
            input=content, text=True, capture_output=True, timeout=10,
        )

    def test_exports_dynamic_role_constants(self):
        self.assertIn("tracker", coord.ROLES)
        for role in ("planner", "executor", "reviewer", "tracker", "solo"):
            self.assertIn(role, coord.ROLES)
        self.assertEqual(coord.RESERVED_ROLES, ("human", "user", "all", "system"))
        for ok in (
            "executor:backend/pi-1",
            "tracker/t1",
            "security_reviewer:auth/c1",
            "human/h1",
            "user/u1",
        ):
            with self.subTest(session=ok):
                self.assertTrue(coord.SESSION.fullmatch(ok), ok)
        for bad in (
            "system/x",
            "all/x",
            "human:slot/x",
            "user:slot/x",
            "../escape",
            "BadRole/x",
            "executor:a:b/x",
            "executor:/x",
        ):
            with self.subTest(bad_session=bad):
                self.assertFalse(coord.SESSION.fullmatch(bad), bad)

    def test_handoff_claim_and_status_accept_dynamic_seats_and_roles(self):
        # handoff accepts dynamic seat-key session identities.
        for actor, next_target, msg in (
            ("executor:backend/pi-1", "tracker/t1 — watch CI", "backend slice done"),
            ("tracker/t1", "planner/p1 — review", "CI green"),
            ("security_reviewer:auth/c1", "planner/p1 — review", "auth audit passed"),
        ):
            with self.subTest(actor=actor):
                res = self.cli(
                    "handoff", "--task", "dyn_roles", "--by", actor,
                    "--msg", msg, "--state", "running", "--next", next_target,
                )
                self.assertEqual(res.returncode, 0, res.stderr)

        # claim accepts dynamic seat-key and dynamic role sessions.
        for idx, session in enumerate(
            ("executor:backend/pi-1", "tracker/t1", "security_reviewer:auth/c1")
        ):
            with self.subTest(claim_session=session):
                res = self.cli(
                    "claim", "--task", "dyn_roles", "--session", session,
                    "--resource", f"host/n{idx}/device/{idx}",
                )
                self.assertEqual(res.returncode, 0, res.stderr)

        # status --role accepts any valid role slug or <role>:<slot>.
        for role in ("executor:backend", "tracker", "security_reviewer:auth", "planner"):
            with self.subTest(role=role):
                res = self.cli(
                    "status", "--task", "dyn_roles", "--role", role, "--format", "json"
                )
                self.assertEqual(res.returncode, 0, res.stderr)
                payload = json.loads(res.stdout)
                self.assertEqual(payload["role"], role)

        # executor:backend still gets base-role guidance.
        res = self.cli(
            "status", "--task", "dyn_roles", "--role", "executor:backend", "--format", "json"
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("role_guidance", json.loads(res.stdout))

    def test_rejects_malformed_and_reserved_roles(self):
        bad_roles = ("system/x", "../escape", "BadRole", "executor:a:b", "human", "user", "all", "system")
        for bad in bad_roles:
            with self.subTest(bad_role=bad):
                res = self.cli(
                    "status", "--task", "dyn_roles", "--role", bad, "--format", "json"
                )
                self.assertEqual(res.returncode, 2, f"{bad}: {res.stdout} {res.stderr}")

        bad_sessions = ("system/x", "all/x", "../escape", "BadRole/x", "executor:a:b/x")
        for idx, bad in enumerate(bad_sessions):
            with self.subTest(bad_session=bad):
                res = self.cli(
                    "claim", "--task", "dyn_roles", "--session", bad,
                    "--resource", f"host/bad{idx}/device/{idx}",
                )
                self.assertEqual(res.returncode, 2, f"{bad}: {res.stdout} {res.stderr}")
