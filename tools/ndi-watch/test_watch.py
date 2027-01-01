"""The program itself, with a small library in the place of NDI."""

import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import ndi_watch
from test_ndi import STAND_IN

HERE = os.path.dirname(os.path.abspath(__file__))


def is_running(pid: int) -> bool:
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0] != "Z"
    # The second one when it goes between the opening and the reading.
    except (FileNotFoundError, ProcessLookupError):
        return False


class WatchTest(unittest.TestCase):
    def test_who_ends_it_ends_its_receivers_too(self):
        # The library waits like this when nothing comes.
        self.ends_with_its_receivers("usleep(20000); return 0;")

    def test_a_library_that_does_not_come_back_does_not_keep_it(self):
        self.ends_with_its_receivers("for (;;) usleep(1000000);")

    def ends_with_its_receivers(self, after_one_picture: str):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        src, library = (os.path.join(tmp.name, name) for name in ("lib.c", "lib.so"))
        code = STAND_IN.replace('"watcher"', f'"{ndi_watch.RECV_NAME}"')
        code = code.replace("if (step++) return 100;", f"if (step++) {{ {after_one_picture} }}")
        with open(src, "w") as f:
            f.write("#include <unistd.h>\n" + code)
        subprocess.run(["cc", "-shared", "-fPIC", "-o", library, src], check=True)
        command = [sys.executable, "ndi_watch.py", "--library", library,
                   "--log-dir", tmp.name, "PC (OUT)", "PC (OUT)"]
        with subprocess.Popen(command, cwd=HERE, stdout=subprocess.PIPE, text=True) as program:
            self.addCleanup(program.kill)
            seen = 0
            for line in program.stdout:
                seen += '"format"' in line
                if seen == 2:
                    break
            with open(f"/proc/{program.pid}/task/{program.pid}/children") as f:
                receivers = [int(pid) for pid in f.read().split()]
            self.assertEqual(len(receivers), 2)
            program.terminate()
            end = time.monotonic() + 5
            while any(map(is_running, [program.pid, *receivers])) and time.monotonic() < end:
                time.sleep(0.05)
            left = [pid for pid in [program.pid, *receivers] if is_running(pid)]
            for pid in left:
                os.kill(pid, signal.SIGKILL)
            self.assertFalse(left)


if __name__ == "__main__":
    unittest.main()
