#!/usr/bin/env python3
"""Native release smoke test of an isolated PlusTune loopback session (no robot)."""
from __future__ import annotations
from contextlib import contextmanager
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit, urljoin
import http.client
import json
import math
import os
import queue
import re
import subprocess
import sys
import threading
import time

ROOT=Path(__file__).resolve().parents[2]

class Client:
    def __init__(self,url:str):
        self.url=url
        self.parsed=urlsplit(url)
        assert self.parsed.scheme=="http" and self.parsed.hostname=="127.0.0.1",url
        assert self.parsed.port and self.parsed.fragment and len(self.parsed.fragment)>=20,url
        self.origin=f"http://127.0.0.1:{self.parsed.port}"
        self.token=self.parsed.fragment
    def request(self,method,path,body=None,*,headers=None,authenticate=True,timeout=30):
        h={"Origin":self.origin}
        if authenticate:h["X-PlusTune-Token"]=self.token
        if headers:h.update(headers)
        if isinstance(body,(dict,list)):
            h["Content-Type"]="application/json";body=json.dumps(body,allow_nan=False).encode()
        elif isinstance(body,str):
            h.setdefault("Content-Type","text/plain");body=body.encode()
        conn=http.client.HTTPConnection("127.0.0.1",self.parsed.port,timeout=timeout)
        try:
            conn.request(method,path,body=body,headers=h);r=conn.getresponse()
            return r.status,r.read(),dict(r.getheaders())
        finally:conn.close()
    def json(self,method,path,body=None,**kw):
        status,data,headers=self.request(method,path,body,**kw)
        assert status==200,(method,path,status,data[:300])
        return json.loads(data)

@contextmanager
def serve(exe:Path):
    # No desktop/browser launch, no device probe. stdout yields the randomly authenticated loopback URL.
    p=subprocess.Popen([str(exe.resolve()),"--serve"],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    lines=queue.Queue()
    def collect():
        for line in p.stdout:lines.put(line.strip())
        lines.put(None)
    threading.Thread(target=collect,daemon=True).start()
    client=None
    try:
        end=time.monotonic()+30
        while time.monotonic()<end:
            line=lines.get(timeout=max(.01,end-time.monotonic()))
            assert line is not None, "Launcher quit without an authenticated loopback URL"
            if line.startswith("http://127.0.0.1:"):
                client=Client(line);break
        assert client, "Loopback launcher did not become ready"
        yield client
    finally:
        try:
            if p.poll() is None and client:
                try:client.request("POST","/api/shutdown",{},timeout=2)
                except (ConnectionError,OSError):pass
            if p.poll() is None:
                try:p.wait(timeout=5)
                except subprocess.TimeoutExpired:p.terminate()
            if p.poll() is None:
                try:p.wait(timeout=5)
                except subprocess.TimeoutExpired:p.kill()
            p.wait(timeout=5)
        finally:
            p.stdout.close();p.stderr.close()

class Assets(HTMLParser):
    def __init__(self,text):
        super().__init__();self.paths=[];self.feed(text)
    def handle_starttag(self,tag,attrs):
        a=dict(attrs)
        if tag=="script" and "src" in a:self.paths.append(a["src"])
        if tag=="link" and a.get("rel")=="stylesheet":self.paths.append(a["href"])

def request_data(mode="static"):
    return dict(mode=mode,targets=[-24,12,36],maxVelocity=60,timeConstant=.2,deadzone=5,
                dt=.01,maxOutput=80,duration=4,initial=dict(kp=3,ki=0,kd=1),budget=96)

def trial_checks(req,r):
    assert len(r["knots"])>=1 and r["evaluations"]>0
    assert math.isfinite(r["score"]) and r["score"]<=r["baselineScore"]+1e-7
    if req["mode"]=="static":assert len(r["knots"])==1
    else:assert len(r["knots"])>=len(set(map(abs,req["targets"])))
    knots=r["knots"]
    assert [x["setpoint"] for x in knots]==sorted(set(x["setpoint"] for x in knots))
    for x in knots:assert all(math.isfinite(x[n]) and x[n]>=0 for n in ("setpoint","kp","ki","kd"))
    assert [t["target"] for t in r["trials"]]==req["targets"]
    for t in r["trials"]+r.get("validationTrials",[]):
        assert t["settlingTime"]>=0 and t["finalError"]>=0 and t["overshoot"]>=0
        assert t["peakOutput"]<=req["maxOutput"]+1e-6
        rows=t["samples"];assert len(rows)>=2
        assert abs(rows[0]["time"])<1e-8
        assert all(b["time"]>a["time"] for a,b in zip(rows,rows[1:]))
        assert all(math.isfinite(s["position"]) and abs(s["output"])<=req["maxOutput"]+1e-6 for s in rows)
        assert math.isclose(rows[-1]["time"],req["duration"],abs_tol=.025)
        assert all(math.isclose(s["target"],t["target"],abs_tol=1e-8) for s in rows)

def main(exe:Path):
    with serve(exe) as c:
        status,html,headers=c.request("GET","/",authenticate=False)
        assert status==200 and "PlusTune" in html.decode(),(status,html[:100])
        assert "default-src 'none'" in headers.get("Content-Security-Policy","")
        assert headers.get("Referrer-Policy")=="no-referrer" and headers.get("Cache-Control")=="no-store"
        assert c.token.encode() not in html,"Session credential must not be server-rendered"
        asset=Assets(html.decode()); assert asset.paths,"UI must include its local CSS/script"
        for path in asset.paths:
            u=urlsplit(urljoin(c.origin+'/',path))
            assert u.scheme=="http" and u.netloc=="127.0.0.1:"+str(c.parsed.port),"Unexpected external UI dependency"
            status,b,_=c.request("GET",u.path,authenticate=False);assert status==200 and len(b)>100,(path,status)
        # Strict origin/host/token checks: even loopback callers without the random token cannot tune.
        req=request_data()
        denied = [
          {"authenticate":False},
          {"headers":{"Origin":"https://offsite.invalid"}},
          {"headers":{"Host":"offsite.invalid"}},
          {"headers":{"X-PlusTune-Token":"wrong-token"}},
        ]
        for kw in denied:
            # With no unread payload, the response must be an explicit 403.
            status,_,_=c.request("POST","/api/tune",None,**kw)
            assert status==403,(kw,status)
            # With data, authentication is checked before reading the body.
            # Closing with unread data may reset the peer on Windows; this is
            # secure refusal too. A valid request must never accept this error.
            try:
                status,_,_=c.request("POST","/api/tune",req,**kw)
            except ConnectionResetError as exc:
                if os.name!='nt' or getattr(exc,'winerror',None)!=10054: raise
            else:
                assert status==403,(kw,status)
        for mode in ["static","motionSetpoint","errorMagnitude"]:
            req=request_data(mode);r=c.json("POST","/api/tune",req);trial_checks(req,r)
            assert r["knots"]==c.json("POST","/api/tune",req)["knots"],mode
            print(f'{mode}: {len(r["knots"])} row(s) / {r["evaluations"]} evaluations / {r["baselineScore"]:.4f} -> {r["score"]:.4f}')
        for req in [
            dict(request_data(),targets=[]),
            dict(request_data(),timeConstant=-1),
            dict(request_data(),maxOutput=0),
            dict(request_data(),mode="unknown"),
        ]:
            status,data,_=c.request("POST","/api/tune",req)
            assert 400<=status<500 and data,(status,data[:100])
        status,data,_=c.request("GET","/sample-step.csv",authenticate=False)
        assert status==200 and data.startswith(b"time,position,output")
        fit=c.json("POST","/api/identify",data,headers={"Content-Type":"text/csv"})
        assert 53<fit["maxVelocity"]<55 and abs(fit["timeConstant"]-.18)<.01
        assert abs(fit["deadzone"]-7)<.5 and fit["fitR2"]>.995 and fit["sampleCount"]==216
        status,_,_=c.request("POST","/api/identify",b'time,position,output\n0,0,0\n',headers={"Content-Type":"text/csv"})
        assert 400<=status<500,status
        status,_,_=c.request("POST","/api/cancel",{})
        assert 200<=status<300 or status==409,status
        print("Fixture-fit workflow, input validation, authenticated loopback and embedded UI assets passed.")
if __name__=="__main__":
    if len(sys.argv)!=2:raise SystemExit("verify_http.py /path/to/plustune")
    main(Path(sys.argv[1]))
