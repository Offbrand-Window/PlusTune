#!/usr/bin/env python3
"""Exercise the real portable capture stack using a native mock PROS terminal and synthetic trace.
Never connects to a device. The compiled fixture verifies command arguments and supports abort testing.
"""
from __future__ import annotations
from pathlib import Path
import csv
import json
import os
import subprocess
import sys
import tempfile
import time
from verify_http import ROOT, serve

def wait(c, predicate, limit=15):
    deadline=time.monotonic()+limit
    while time.monotonic()<deadline:
        s=c.json("GET","/api/capture/status")
        if predicate(s):return s
        time.sleep(.075)
    raise AssertionError("Capture status timeout: "+str(s)[:300])

MOCK=r'''
use std::{env,thread,time::Duration,io::{self,Write}};
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args != ["terminal","--no-banner","--backend","solo","v5"] {
        eprintln!("Incorrect terminal command: {:?}",args);std::process::exit(5);
    }
    let name=env::current_exe().unwrap();
    // Hold forever in the second run; cancellation should terminate this child without saving CSV.
    if name.parent().unwrap().file_name().unwrap().to_string_lossy()=="wait" {
        std::fs::write(name.with_extension("ready"),b"ready").unwrap();
        thread::sleep(Duration::from_secs(30));return;
    }
    let stdout=io::stdout();
    let mut out=stdout.lock();
    writeln!(&mut out,"non-telemetry diagnostic").unwrap();
    out.write_all(include_bytes!("frame.txt")).unwrap();
    out.flush().unwrap();
    thread::sleep(Duration::from_secs(20));
}
'''

def main(exe:Path):
    suffix=".exe" if os.name=="nt" else ""
    with tempfile.TemporaryDirectory(prefix="plustune-mock-pros-") as td:
        d=Path(td);source=d/'mock.rs';mock=d/'success'/('pros'+suffix);idle=d/'wait'/('pros'+suffix)
        mock.parent.mkdir();idle.parent.mkdir()
        samples=list(csv.DictReader((ROOT/'bridge/synthetic-step.csv').read_text().splitlines()))
        frame=[f"PT1,BEGIN,{len(samples)}"]
        for i,r in enumerate(samples):
            frame.append(f'PT1,{i},{round(float(r["time"])*1000)},{r["position"]},{r["output"]}')
        frame.append(f'PT1,END,{len(samples)}')
        (d/'frame.txt').write_text('\n'.join(frame)+'\n',encoding='ascii')
        source.write_text(MOCK,encoding='utf8')
        subprocess.run(["rustc",str(source),"-o",str(mock)],check=True,timeout=30)
        import shutil;shutil.copy2(mock,idle)
        with serve(exe) as c:
            # API startup and helper cancellation must not lose a captured, well-formed trace.
            status,data,_=c.request("POST","/api/capture/start",{"port":"","prosPath":str(mock)})
            assert 200<=status<300,(status,data)
            s=wait(c,lambda s:not s["active"])
            assert s.get("sampleCount")==216 and s.get("csv"),str(s)[:500]
            fit=c.json("POST","/api/identify",s["csv"].encode(),headers={"Content-Type":"text/csv"})
            assert 53<fit["maxVelocity"]<55 and abs(fit["timeConstant"]-.18)<.01
            print("Mocked native PROS -> capture API -> checked numbered frames -> CSV -> measured fit passed.")
            status,data,_=c.request("POST","/api/capture/start",{"port":"","prosPath":str(idle)})
            assert 200<=status<300,(status,data)
            ready=idle.with_suffix(".ready")
            end=time.monotonic()+15
            while not ready.exists() and time.monotonic()<end:time.sleep(.05)
            assert ready.exists(),"Mock idle terminal never launched"
            status,data,_=c.request("POST","/api/capture/stop",{})
            assert 200<=status<300,(status,data)
            s=wait(c,lambda s:not s["active"])
            assert not s.get("csv") and s.get("sampleCount",0)==0,s
            assert "cancel" in str(s.get("status","")).lower() or "stop" in str(s.get("status","")).lower(),s
            print("Capture cancellation left no partial trace.")
    # Unit/integration capture tests additionally check corrupt, truncated and timeout traces and real child cleanup.
    subprocess.run([sys.executable,str(ROOT/'bridge/test_capture.py')],check=True,timeout=90)
if __name__=="__main__":
    if len(sys.argv)!=2: raise SystemExit("verify_capture.py /path/to/plustune")
    main(Path(sys.argv[1]))
