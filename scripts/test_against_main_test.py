import importlib.util
from pathlib import Path
import tempfile
import unittest

SCRIPT_PATH = Path(__file__).resolve().parent / "test-against-main.py"
SPEC = importlib.util.spec_from_file_location("test_against_main", SCRIPT_PATH)
assert SPEC and SPEC.loader
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)


def _write_crate(directory: Path, name: str) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "Cargo.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "0.1.0"\n\n[[bin]]\nname = "ignored-bin"\n',
        encoding="utf-8",
    )


class TestAgainstMainTests(unittest.TestCase):
    def test_discovers_renamed_crates_from_repos_dir(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            _write_crate(base / "leyline-audio-graph" / "crates" / "leyline", "leyline-audio-graph")
            _write_crate(base / "wayfinder-interactive-music" / "crates" / "wayfinder", "wayfinder-music")
            _write_crate(base / "cantrips-audio-dsp" / "crates" / "cantrips", "cantrips")
            _write_crate(base / "cantrips-audio-dsp" / "crates" / "cantrips-synth", "cantrips-synth")
            _write_crate(base / "unrelated-repo", "not-ours")

            patches = MOD.resolve_patches(repos_dir=base)
            self.assertEqual(
                sorted(patches.keys()),
                ["cantrips", "cantrips-synth", "leyline-audio-graph", "wayfinder-music"],
            )
            self.assertTrue(str(patches["leyline-audio-graph"]).endswith("leyline-audio-graph/crates/leyline"))
            self.assertTrue(str(patches["wayfinder-music"]).endswith("wayfinder-interactive-music/crates/wayfinder"))

    def test_explicit_repo_and_crate_override(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            _write_crate(base / "my-leyline", "leyline-audio-graph")
            _write_crate(base / "my-cantrips" / "crates" / "cantrips", "cantrips")

            patches = MOD.resolve_patches(
                explicit_repos=[
                    f"leyline-audio-graph={base / 'my-leyline'}",
                    f"cantrips={base / 'my-cantrips'}",
                ]
            )
            self.assertEqual(sorted(patches.keys()), ["cantrips", "leyline-audio-graph"])

    def test_build_commands_dry_run_and_flags(self) -> None:
        patches = {
            "cantrips": Path("/tmp/cantrips"),
            "leyline-audio-graph": Path("/tmp/leyline"),
        }
        cmds = MOD.build_commands(
            patches=patches,
            blueprints=["patch-bay"],
            release=True,
            self_test=True,
        )
        self.assertEqual(len(cmds), 2)
        self.assertIn('--config', cmds[0])
        self.assertIn('patch.crates-io.cantrips.path="/tmp/cantrips"', cmds[0])
        self.assertIn('patch.crates-io.leyline-audio-graph.path="/tmp/leyline"', cmds[0])
        self.assertEqual(cmds[0][-3:], ["-p", "patch-bay", "--release"])
        self.assertEqual(cmds[1][-5:], ["--release", "-p", "patch-bay", "--", "--self-test"])

    def test_lockfile_is_restored_after_command(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lock = root / "Cargo.lock"
            original = b"# original lockfile\n"
            lock.write_bytes(original)

            # Simulate a command mutating Cargo.lock.
            code = MOD.run_with_lockfile_guard(
                root,
                [["python3", "-c", "open('Cargo.lock', 'wb').write(b'mutated')"]],
                dry_run=False,
            )
            self.assertEqual(code, 0)
            self.assertEqual(lock.read_bytes(), original)

    def test_dry_run_executes_nothing_and_leaves_lockfile(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lock = root / "Cargo.lock"
            lock.write_bytes(b"keep")
            code = MOD.run_with_lockfile_guard(
                root,
                [["nonexistent-command-should-not-run"]],
                dry_run=True,
            )
            self.assertEqual(code, 0)
            self.assertEqual(lock.read_bytes(), b"keep")


if __name__ == "__main__":
    unittest.main()
