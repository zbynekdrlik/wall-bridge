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
    except FileNotFoundError:
        return False


class WatchTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = tmp.name
        src, self.library = (os.path.join(tmp.name, name) for name in ("lib.c", "lib.so"))
        # One picture, and then it waits as the library does when nothing comes.
        code = STAND_IN.replace('"watcher"', f'"{ndi_watch.RECV_NAME}"')
        code = code.replace("if (step++) return 100;", "if (step++) { usleep(20000); return 0; }")
        with open(src, "w") as f:
            f.write("#include <unistd.h>\n" + code)
        subprocess.run(["cc", "-shared", "-fPIC", "-o", self.library, src], check=True)

    def test_who_ends_it_ends_its_receivers_too(self):
        command = [sys.executable, "ndi_watch.py", "--library", self.library,
                   "--log-dir", self.dir, "PC (OUT)", "PC (OUT)"]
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
            for pid in receivers:
                self.addCleanup(lambda pid=pid: is_running(pid) and os.kill(pid, signal.SIGKILL))
            program.terminate()
            program.wait(10)
            end = time.monotonic() + 5
            while any(map(is_running, receivers)) and time.monotonic() < end:
                time.sleep(0.05)
            self.assertFalse([pid for pid in receivers if is_running(pid)])


if __name__ == "__main__":
    unittest.main()
