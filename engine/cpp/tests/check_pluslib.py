#!/usr/bin/env python3
"""Optional source-level PID parity test. Usage: python3 tests/check_pluslib.py /path/to/PlusLib"""
import subprocess, sys, tempfile
from pathlib import Path
root=Path(sys.argv[1]).resolve()
cpp=Path(__file__).resolve().parents[1]
util=(root/'include/lemlib/util.hpp').read_text()
sign=next(line for line in util.splitlines() if 'constexpr T sgn(T value)' in line)
with tempfile.TemporaryDirectory(prefix='tuner-pid-parity-') as tmp:
    tmp=Path(tmp)
    # The PID translation unit needs only sgn from util.hpp. Omit unrelated
    # PROS robot headers using precisely the function from this checkout.
    (tmp/'util.hpp').write_text('#pragma once\nnamespace lemlib {\n'+sign+'\n}\n')
    exe=tmp/'test'
    subprocess.run(['c++','-std=c++20','-O2','-I'+str(tmp),'-I'+str(root/'include/lemlib'),
        '-I'+str(root/'include'),str(root/'src/lemlib/pid.cpp'),str(cpp/'simulation.cpp'),
        str(cpp/'tests/check_pluslib.cpp'),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True)
