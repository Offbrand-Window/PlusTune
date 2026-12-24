#!/usr/bin/env python3
"""Release-gate black-box checks. Exercises the same bundled helpers the UI launches."""
from pathlib import Path
import io, json, math, os, subprocess, sys, tempfile, time, zipfile

root=Path(__file__).resolve().parents[1]
app=Path(sys.argv[1]) if len(sys.argv)>1 else root/"dist/PlusTune.app"
res=app/"Contents/Resources"; exe=res/"plus-tune"
assert exe.is_file(), "Build the application first"
def run(args=(),stdin=b'',fail=False,timeout=45):
    p=subprocess.run([str(exe),*args],input=stdin,capture_output=True,timeout=timeout,check=False)
    if fail:
        assert p.returncode and not p.stdout.strip() and p.stderr.strip(), (p.returncode,p.stdout[:256],p.stderr[:256])
        return
    assert p.returncode==0,(args,p.stderr.decode()[:400]); return json.loads(p.stdout)
def blob(obj): return json.dumps(obj,allow_nan=False).encode()
base=dict(mode="static",targets=[-24,12,36],maxVelocity=60,timeConstant=.2,deadzone=5,
          dt=.01,maxOutput=80,duration=4,initial=dict(kp=3,ki=0,kd=1),budget=96)
for mode in ["static","motionSetpoint","errorMagnitude"]:
    req=dict(base,mode=mode); got=run(stdin=blob(req))
    assert got["knots"] and got["evaluations"]>0
    assert math.isfinite(got["score"]) and got["score"]<=got["baselineScore"]+1e-7,(mode,got["score"],got["baselineScore"])
    if mode=="static": assert len(got["knots"])==1
    else: assert len(got["knots"])>=len(set(map(abs,req["targets"])))
    assert [k["setpoint"] for k in got["knots"]]==sorted(set(k["setpoint"] for k in got["knots"]))
    for k in got["knots"]: assert all(math.isfinite(k[n]) and k[n]>=0 for n in ("kp","ki","kd","setpoint"))
    assert sorted(t["target"] for t in got["trials"])==sorted(req["targets"])
    for t in got["trials"]+got.get("validationTrials",[]):
        assert t["finalError"]>=0 and t["overshoot"]>=0 and t["settlingTime"]>=0
        assert t["peakOutput"]<=req["maxOutput"]+1e-6
        rows=t["samples"]; assert len(rows)>=2; assert abs(rows[0]["time"])<1e-8
        assert all(b["time"]>a["time"] for a,b in zip(rows,rows[1:]))
        assert all(math.isfinite(r["position"]) and abs(r["output"])<=req["maxOutput"]+1e-6 for r in rows)
        assert math.isclose(rows[-1]["time"],req["duration"],abs_tol=.025)
        assert all(math.isclose(r["target"],t["target"],abs_tol=1e-8) for r in rows)
    # Nondeterminism would make classroom and practice runs hard to reproduce.
    assert got["knots"]==run(stdin=blob(req))["knots"]
    print(f'{mode}: {len(got["knots"])} row(s), {got["evaluations"]} evaluations, score {got["baselineScore"]:.4f} -> {got["score"]:.4f}')
for bad in [dict(base,mode="notAMode"),dict(base,targets=[]),dict(base,timeConstant=-1),dict(base,dt=0),dict(base,maxOutput=0)]:
    run(stdin=blob(bad),fail=True)
run(stdin=b'not-json',fail=True); run(stdin=b' '*65537,fail=True)
run(['--identify'],stdin=b'time,position,output\n0,0,0\n0.01,0,0\n',fail=True)
csv=(res/"bridge/synthetic-step.csv").read_bytes()
fitted=run(['--identify'],stdin=csv)
assert all(math.isfinite(fitted[n]) and fitted[n]>0 for n in ('maxVelocity','timeConstant'))
assert fitted["deadzone"]>=0; print('Measured-model fixture:', json.dumps({k:v for k,v in fitted.items() if not isinstance(v,(list,dict))})[:1024])
# Cancellation when waiting for input cannot block on an open pipe.
with subprocess.Popen([str(exe)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE) as p:
    time.sleep(.05); p.terminate(); p.communicate(timeout=1.5); assert p.returncode<0
print('Malformed/oversized imports rejected; worker cancelled cleanly.')
