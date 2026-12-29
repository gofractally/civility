#!/usr/bin/env python3
"""Process-scoped ANE runtime diagnostics. The input is a fixed synthetic test suite."""
from pathlib import Path
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time

here=Path(__file__).resolve().parent
cmd=[str(Path(sys.argv[1]).resolve()),str(here.parent.parent/'models'),str(here/'fixtures.txt'),'ane','1']
with tempfile.TemporaryFile(mode="w+",encoding="utf-8",errors="replace") as log:
    child=subprocess.Popen(["/bin/sh","-c",'kill -STOP $$; exec "$@"',"profile",*cmd],
                           stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    capture=None
    try:
        pid,state=os.waitpid(child.pid,os.WUNTRACED)
        if not os.WIFSTOPPED(state):
            raise RuntimeError("Test process did not pause")
        capture=subprocess.Popen(["/usr/bin/log","stream","--style","compact","--level","debug",
                                  "--process",str(pid),"--timeout","90"],
                                 stdout=log,stderr=subprocess.DEVNULL)
        time.sleep(1)
        if capture.poll() is not None:
            raise RuntimeError("Log stream unavailable")
        child.send_signal(signal.SIGCONT)
        out,_=child.communicate(timeout=80)
        if child.returncode:
            raise RuntimeError("Model test failed")
        n=len(json.loads(out)['scores'])
        time.sleep(1)
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        if capture and capture.poll() is None:
            capture.send_signal(signal.SIGINT)
            capture.wait(timeout=5)
    log.seek(0)
    codes=[int(m[1],16) for line in log if
           (m:=re.search(r"ANEProgramProcessRequestDirect\(\) status=(0x[0-9a-fA-F]+)",line))]
    print(json.dumps(dict(inputs=n,ane_requests_ok=codes.count(0),ane_request_errors=len(codes)-codes.count(0))))
    if not codes or any(codes):
        raise SystemExit("Runtime evidence unavailable or inconclusive")
