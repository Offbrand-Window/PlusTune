import csv,os,pathlib,signal,subprocess,sys,tempfile,time,unittest
HERE=pathlib.Path(__file__).resolve().parent
def frame():
    rows=list(csv.DictReader((HERE/'synthetic-step.csv').read_text().splitlines()))
    body=[f"PT1,{i},{round(float(r['time'])*1000)},{r['position']},{r['output']}" for i,r in enumerate(rows)]
    return f"stdout unrelated\nPT1,BEGIN,{len(rows)}\n"+"\n".join(body)+f"\nPT1,END,{len(rows)}\n"
class TestCapture(unittest.TestCase):
    def invoke(self,root,raw):
        replay=root/'stream';replay.write_text(raw)
        return subprocess.run([sys.executable,HERE/'plus-capture','--out',root/'result.csv','--replay',replay],capture_output=True,timeout=5)
    def test_replay(self):
        with tempfile.TemporaryDirectory() as td:
            p=pathlib.Path(td);self.assertEqual(self.invoke(p,frame()).returncode,0)
            rows=(p/'result.csv').read_text().splitlines();self.assertEqual(len(rows),217);self.assertEqual(rows[0],'time,position,output')
            self.assertNotEqual(self.invoke(p,frame()).returncode,0) # never clobber
    def test_bad_frames(self):
        for value in [frame().replace('PT1,20,','PT1,21,'),frame().replace('PT1,END,216',''),frame().replace('PT1,END,216','PT1,END,215'),frame().replace('PT1,BEGIN,216','PT1,ABORT'),frame().replace('PT1,0,0,0.00000,0','PT1,0,0,NaN,0')]:
            with tempfile.TemporaryDirectory() as td:
                p=pathlib.Path(td);self.assertNotEqual(self.invoke(p,value).returncode,0);self.assertFalse((p/'result.csv').exists())
    def test_fake_pros_terminal_pty(self):
        with tempfile.TemporaryDirectory() as td:
            p=pathlib.Path(td);f=p/'pros';f.write_text('#!'+sys.executable+'\nimport os,sys,time\nassert os.isatty(0) and os.isatty(1)\nassert sys.argv[1:]==["terminal","--no-banner","--backend","solo","v5"]\nprint('+repr(frame())+',flush=True)\ntime.sleep(15)\n');f.chmod(0o755)
            r=subprocess.run([sys.executable,HERE/'plus-capture','--pros',f,'--out',p/'captured.csv','--timeout','3'],capture_output=True,timeout=7)
            self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(len((p/'captured.csv').read_text().splitlines()),217)
    def test_cancel_does_not_leave_terminal(self):
        with tempfile.TemporaryDirectory() as td:
            p=pathlib.Path(td);f=p/'pros';f.write_text('#!'+sys.executable+'\nimport os,time,pathlib\npathlib.Path('+repr(str(p/'pid'))+').write_text(str(os.getpid()))\ntime.sleep(30)\n');f.chmod(0o755)
            child=subprocess.Popen([sys.executable,HERE/'plus-capture','--pros',f,'--out',p/'captured.csv'],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            for _ in range(70):
                if (p/'pid').exists():break
                time.sleep(.03)
            self.assertTrue((p/'pid').exists());pid=int((p/'pid').read_text());child.terminate();child.communicate(timeout=5)
            with self.assertRaises(ProcessLookupError):os.kill(pid,0)
            self.assertFalse((p/'captured.csv').exists())
if __name__=='__main__':unittest.main()
