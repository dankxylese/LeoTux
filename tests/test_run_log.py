"""One log a run: a launch truncates only its own log, so no run loses its evidence.

    python3 -I tests/test_run_log.py

`linux/run.sh` truncates the layer's log at every launch, so a run's only evidence used to be
whatever had been copied by hand before the next launch started — three rows of
`docs/knowledge-base/run-performance-tracker.md` read "not recorded — read live, log overwritten",
and `run-dirs/leotux-645cc19/alloc-fix-1.play.log` (61 MB) exists only because it was copied at the
end of that session.

The mechanism is `LARP_RUN_NAME`, read by `linux/run.sh` through the two helpers `linux/common.sh`
keeps: with a name the run's log is `<name>.play.log` beside the unnamed `play.log`, written by that
run **from its first byte**, so a successor cannot truncate it and nothing is ever copied — the
reason a 61 MB log costs the naming nothing. Without a name nothing changes: `play.log`, truncated
at launch, as before.

Each test runs `linux/run.sh` end to end on this host against a throw-away repository (a copy of
`linux/`, and a stand-in `larp.exe` file), a throw-away data dir, a throw-away Proton, and a
stand-in `umu-run` that writes the two lines the batch file would have written. No Wine, no title,
no GPU, no game data, nothing written outside the temporary directory; the assertions are on which
log files exist after consecutive launches and what each of them holds.
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LINUX = ROOT / "linux"

# What the stand-in `umu-run` does in place of `cmd /c <batch>`: it reads the batch file
# `linux/run.sh` wrote and writes the two lines that batch's own redirect names — the layer's
# output, then its exit code — to that target. Reading the batch rather than an environment
# variable is the point: the batch's redirect to `LOG_WIN` is what carries larp's output under
# Wine, including the `LOG_WIN` recomputed when a log falls back to another path, so a
# `LOG_WIN` that disagrees with the run's log has to fail here.
STAND_IN_UMU = r"""#!/usr/bin/env bash
# umu-run cmd /c "<batch>": the batch is the last argument, as a Z: path.
batch="${!#}"
case "$batch" in Z:*) batch="${batch#Z:}" ;; esac
batch="${batch//\\//}"
log="$(sed -n 's/^.* > "\(.*\)" 2>&1$/\1/p' "$batch" | head -n 1)"
[ -n "$log" ] || { printf 'stand-in umu-run: no redirect in %s\n' "$batch" >&2; exit 90; }
case "$log" in Z:*) log="${log#Z:}" ;; esac
log="${log//\\//}"
printf 'synthetic launch %s\n' "${LARP_RUN_NAME:-unnamed}" >> "$log"
printf '[larp exited with code 0]\n' >> "$log"
exit 0
"""


def find_collating_locale():
    """A UTF-8 locale in which bash's `[A-Za-z0-9]` ranges are collation-based, or None.

    Probed, not assumed: `C.UTF-8` collates like C and cannot show the hazard, and which
    installed locale does depends on the host's glibc. The probe asks exactly the question the
    allowlist asks — does an accented letter fall inside the `a-z` range?
    """
    try:
        out = subprocess.run(["locale", "-a"], capture_output=True, text=True, timeout=60).stdout
    except (OSError, subprocess.SubprocessError):
        return None
    candidates = [line.strip() for line in out.splitlines()
                  if line.strip().lower().replace("-", "").endswith("utf8")]
    candidates.sort(key=lambda name: name.lower().startswith("c."))  # C.UTF-8 last: it is C
    probe = '[[ "a\u00e9" =~ ^[a-z]+$ ]]'
    for name in candidates:
        env = {"PATH": "/usr/bin:/bin", "LANG": name, "LC_ALL": name}
        try:
            done = subprocess.run(["bash", "-c", probe], env=env,
                                  capture_output=True, timeout=60)
        except (OSError, subprocess.SubprocessError):
            continue
        if done.returncode == 0:
            return name
    return None


COLLATING_LOCALE = find_collating_locale()


class RunLogTest(unittest.TestCase):
    """`linux/run.sh` end to end on fakes: which log each launch writes."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="leotux-run-log-"))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)

        # The repository `linux/run.sh` has to believe it is in: its own scripts, and the
        # binary and directories it insists on before it will launch anything.
        self.repo = self.tmp / "repo"
        (self.repo / "linux").mkdir(parents=True)
        for name in ("run.sh", "common.sh"):
            shutil.copy2(LINUX / name, self.repo / "linux" / name)
        exe = self.repo / "target" / "x86_64-pc-windows-msvc" / "release"
        exe.mkdir(parents=True)
        (exe / "larp.exe").write_bytes(b"")

        # Everything else lives outside that repository, as the real harness requires.
        self.data = self.tmp / "data"
        self.cache = self.tmp / "cache"
        self.prefix = self.tmp / "prefix"
        (self.prefix / "pfx").mkdir(parents=True)
        (self.prefix / "pfx" / "system.reg").write_text("")
        self.proton = self.tmp / "proton"
        self.proton.mkdir()
        (self.proton / "proton").write_text("")
        self.game = self.tmp / "game" / "game_scarlett_master.exe"
        self.game.parent.mkdir()
        self.game.write_bytes(b"")
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        umu = self.bin / "umu-run"
        umu.write_text(STAND_IN_UMU)
        umu.chmod(0o755)
        for name in ("home", "cfg", "tmp"):
            (self.tmp / name).mkdir()

    # --- the fixture's own two verbs -------------------------------------------------------

    def env(self, run_name=None, **extra):
        """The environment run.sh gets: nothing inherited that could change its behaviour."""
        env = {
            "PATH": str(self.bin) + ":" + os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.tmp / "home"),
            "TMPDIR": str(self.tmp / "tmp"),
            "LANG": "C",
            "LC_ALL": "C",
            "XDG_CONFIG_HOME": str(self.tmp / "cfg"),
            # No `~/.config/larp/linux.env` from this machine: it would set LARP_* for the test.
            "LARP_LINUX_CONFIG": "/dev/null",
            "LARP_LINUX_DATA": str(self.data),
            "LARP_LINUX_CACHE": str(self.cache),
            "WINEPREFIX": str(self.prefix),
            "PROTONPATH": str(self.proton),
            "LARP_NO_NIX_AUTO": "1",
        }
        if run_name is not None:
            env["LARP_RUN_NAME"] = run_name
        env.update(extra)
        return env

    def launch(self, run_name=None, args=(), **extra):
        """One `linux/run.sh` launch, the way `play.sh --run` starts it; returns the result."""
        return subprocess.run(
            ["bash", str(self.repo / "linux" / "run.sh"), str(self.game), *args],
            env=self.env(run_name, **extra), capture_output=True, text=True, timeout=300,
        )

    def launched(self, run_name=None, **extra):
        result = self.launch(run_name, **extra)
        self.assertEqual(
            result.returncode, 0,
            "the launch failed (exit %d)\nstderr:\n%s" % (result.returncode, result.stderr))
        return result

    def names(self):
        """The log files in the data dir (run.sh also makes `data/` there for the title)."""
        if not self.data.is_dir():
            return []
        return sorted(p.name for p in self.data.iterdir() if p.is_file())

    def read(self, path):
        self.assertTrue(path.is_file(), "no %s; the data dir holds %s" % (path, self.names()))
        return path.read_text(encoding="utf-8", errors="replace")

    # --- what the mechanism must do -------------------------------------------------------

    def test_a_named_run_writes_the_log_under_its_name(self):
        self.launched("first-run")
        log = self.data / "first-run.play.log"
        self.assertIn("synthetic launch first-run", self.read(log))
        # A named run writes its own file only: nothing is left in the unnamed log for the next
        # launch to truncate, and nothing was copied after the fact.
        self.assertFalse(
            (self.data / "play.log").exists(),
            "a named run also wrote play.log: %s" % self.names())
        self.assertEqual(self.names(), ["first-run.play.log"])

    def test_two_consecutive_named_launches_leave_two_logs(self):
        self.launched("first-run")
        self.launched("second-run")
        first = self.read(self.data / "first-run.play.log")
        second = self.read(self.data / "second-run.play.log")
        self.assertIn("synthetic launch first-run", first)
        self.assertNotIn("second-run", first, "the second launch wrote into the first's log")
        self.assertIn("synthetic launch second-run", second)
        self.assertNotIn("first-run", second)

    def test_an_unnamed_launch_still_writes_and_truncates_play_log(self):
        # Today's behaviour, unchanged: no name, play.log, truncated at launch.
        self.launched()
        self.launched()
        play = self.read(self.data / "play.log")
        self.assertIn("synthetic launch unnamed", play)
        self.assertEqual(
            play.count("synthetic launch"), 1,
            "play.log was not truncated at launch:\n%s" % play)

    def test_an_unnamed_launch_cannot_truncate_a_named_log(self):
        # The defect this exists for: the successor must not eat the predecessor's evidence.
        self.launched("kept-run")
        before = self.read(self.data / "kept-run.play.log")
        self.launched()
        self.launched()
        self.assertEqual(self.read(self.data / "kept-run.play.log"), before)
        self.assertEqual(self.read(self.data / "play.log").count("synthetic launch"), 1)

    def test_a_refused_name_warns_and_still_runs_on_play_log(self):
        # A name is a file name and nothing else: a path is refused rather than followed, the
        # run still happens, and the warning says where the log went.
        for name in ("../escape", "sub/dir", ".hidden", "-leading-dash", "a" * 200):
            with self.subTest(name=name):
                if (self.data / "play.log").exists():
                    (self.data / "play.log").unlink()
                result = self.launched(name)
                self.assertIn("LARP_RUN_NAME", result.stderr, "no warning for %r" % name)
                self.assertIn("synthetic launch", self.read(self.data / "play.log"))
                self.assertFalse((self.tmp / "escape.play.log").exists())
                self.assertFalse((self.data / "sub").exists())
                self.assertEqual(self.names(), ["play.log"])

    def test_a_large_previous_log_is_neither_copied_nor_truncated(self):
        # 60+ MB is the size this had to survive: a named launch must not read it, copy it or
        # truncate it, at any size — the run's own log is named, so the old file is not touched.
        self.data.mkdir(parents=True, exist_ok=True)
        previous = self.data / "play.log"
        with open(previous, "wb") as handle:
            handle.truncate(64 * 1024 * 1024)          # sparse: the size, not the disk
        self.launched("big-run")
        self.assertEqual(previous.stat().st_size, 64 * 1024 * 1024)
        self.assertIn("synthetic launch big-run", self.read(self.data / "big-run.play.log"))

    def test_a_named_log_that_cannot_be_opened_falls_back_and_says_so(self):
        # "Never fails a run": the named file cannot be opened here (a directory sits where it
        # should be), so the run writes the unnamed log and the warning says which. The batch's
        # redirect is the one that carries it, so the stand-in writes where the batch says.
        self.data.mkdir(parents=True, exist_ok=True)
        (self.data / "blocked-run.play.log").mkdir()
        result = self.launched("blocked-run")
        self.assertIn("cannot be written", result.stderr)
        self.assertIn("synthetic launch blocked-run", self.read(self.data / "play.log"))
        # One line naming the refused path - our warning. bash's own "Is a directory" message
        # (localised, and the thing the operator would read first) must not get through.
        named = [line for line in result.stderr.splitlines() if "blocked-run.play.log" in line]
        self.assertEqual(len(named), 1, "stderr:\n%s" % result.stderr)

    @unittest.skipUnless(COLLATING_LOCALE,
                         "no installed UTF-8 locale collates [A-Za-z0-9]: the arm cannot show it")
    def test_a_non_ascii_name_is_refused_in_a_collating_locale(self):
        # bash's [A-Za-z0-9] ranges are collation-based in a UTF-8 locale, so `café` and `a½` were
        # accepted there while LC_ALL=C refused them — and an accepted name goes verbatim into
        # LOG_WIN, inside a .cmd that Wine's cmd.exe decodes as ANSI, so the redirect can create a
        # differently named file while the tail and the exit-code read watch the intended one.
        # The allowlist must not be the locale's.
        for name in ("caf\u00e9", "a\u00bd"):
            with self.subTest(locale=COLLATING_LOCALE, name=name):
                result = self.launched(name, LANG=COLLATING_LOCALE, LC_ALL=COLLATING_LOCALE)
                self.assertIn("LARP_RUN_NAME", result.stderr)
                self.assertIn("synthetic launch", self.read(self.data / "play.log"))
                self.assertEqual(self.names(), ["play.log"])

    def test_print_env_does_not_claim_a_refused_name(self):
        # A refused name warned about on stderr must not be printed beside LOG_WIN on play.log as
        # if it were in force: one story, not two.
        result = self.launch("../escape", args=("--print-env",))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("refused", result.stdout)
        log_win = next(line for line in result.stdout.splitlines() if line.startswith("LOG_WIN:"))
        self.assertTrue(log_win.endswith("play.log"), log_win)
        self.assertNotIn("escape", log_win)

    def test_print_env_keeps_a_refused_name_on_one_line(self):
        # The name arrives in an environment variable, so it can hold anything — a newline
        # included. One name, one line, or the printed block reads as two entries and the
        # capture a run directory takes is wrong in a way nobody notices.
        result = self.launch("a\nb", args=("--print-env",))
        self.assertEqual(result.returncode, 0, result.stderr)
        rows = [line for line in result.stdout.splitlines() if line.startswith("LARP_RUN_NAME:")]
        self.assertEqual(len(rows), 1, result.stdout)
        self.assertIn("refused", rows[0])
        self.assertIn("\\n", rows[0], "the name's newline is not escaped: %r" % rows[0])
        self.assertNotIn("\nb\n", result.stdout)

    def test_print_env_names_the_log_the_run_will_write(self):
        # A run directory captures `linux/run.sh --print-env` before the launch; it has to say
        # which file this run writes, or the capture records the wrong path. No
        # LARP_PRELOAD_THREADS here: the printed block must not need a variable nobody set.
        result = self.launch("first-run", args=("--print-env",))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("first-run.play.log", result.stdout)
        self.assertIn("LARP_RUN_NAME", result.stdout)

    # --- T30-27: the three dense-scene switches default on --------------------------------

    SWITCH_DEFAULTS = (
        ("LARP_HOST_FLOAT", "24"),
        ("LARP_FED_GPU_UPLOAD", "1"),
        ("LARP_SUBMIT_AHEAD", "1"),
    )

    def printed_switches(self, **extra):
        result = self.launch(args=("--print-env",), **extra)
        self.assertEqual(result.returncode, 0, result.stderr)
        rows = {}
        for line in result.stdout.splitlines():
            for name, _ in self.SWITCH_DEFAULTS:
                if line.startswith(name + ":"):
                    rows[name] = line.split(":", 1)[1].strip()
        for name, _ in self.SWITCH_DEFAULTS:
            self.assertIn(name, rows, "%s missing from --print-env:\n%s" % (name, result.stdout))
        return rows

    def test_run_sh_exports_the_dense_scene_switch_defaults(self):
        # A direct `linux/run.sh` launch gets the same defaults the launcher composes.
        rows = self.printed_switches()
        self.assertEqual(rows, dict(self.SWITCH_DEFAULTS))

    def test_a_hand_set_switch_in_the_environment_beats_the_default(self):
        rows = self.printed_switches(
            LARP_HOST_FLOAT="0", LARP_FED_GPU_UPLOAD="0", LARP_SUBMIT_AHEAD="0",
        )
        self.assertEqual(rows, {"LARP_HOST_FLOAT": "0", "LARP_FED_GPU_UPLOAD": "0",
                                "LARP_SUBMIT_AHEAD": "0"})

    def test_linux_env_beats_the_default_and_the_environment_beats_linux_env(self):
        cfg = self.tmp / "switch-linux.env"
        cfg.write_text(
            "LARP_HOST_FLOAT=0\nLARP_FED_GPU_UPLOAD=0\nLARP_SUBMIT_AHEAD=0\n",
            encoding="utf-8",
        )
        rows = self.printed_switches(LARP_LINUX_CONFIG=str(cfg))
        self.assertEqual(rows, {"LARP_HOST_FLOAT": "0", "LARP_FED_GPU_UPLOAD": "0",
                                "LARP_SUBMIT_AHEAD": "0"})
        rows = self.printed_switches(LARP_LINUX_CONFIG=str(cfg), LARP_HOST_FLOAT="8")
        self.assertEqual(rows["LARP_HOST_FLOAT"], "8", "the environment did not beat linux.env")
        self.assertEqual(rows["LARP_FED_GPU_UPLOAD"], "0")


if __name__ == "__main__":
    unittest.main()
