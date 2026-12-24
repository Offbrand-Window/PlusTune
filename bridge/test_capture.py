"""No robot is accessed: replay and exercise the native process transport on this OS."""
import csv, importlib.machinery, importlib.util, os, pathlib, subprocess, sys, tempfile, threading, time, unittest
HERE=pathlib.Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader('capture_helper',str(HERE/'plus-capture'))
spec=importlib.util.spec_from_loader(loader.name,loader)
capture=importlib.util.module_from_spec(spec);loader.exec_module(capture)

def frame():
    rows=list(csv.DictReader((HERE/'synthetic-step.csv').read_text().splitlines()))
    body=[f"PT1,{i},{round(float(r['time'])*1000)},{r['position']},{r['output']}" for i,r in enumerate(rows)]
    return f"stdout unrelated\nPT1,BEGIN,{len(rows)}\n"+"\n".join(body)+f"\nPT1,END,{len(rows)}\n"

def pid_alive(pid):
    if os.name!='nt':
        try:os.kill(pid,0);return True
        except ProcessLookupError:return False
    import ctypes as c
    from ctypes import wintypes as w
    k=c.WinDLL('kernel32',use_last_error=True)
    k.OpenProcess.argtypes=[w.DWORD,w.BOOL,w.DWORD]; k.OpenProcess.restype=w.HANDLE
    k.GetExitCodeProcess.argtypes=[w.HANDLE,c.POINTER(w.DWORD)];k.GetExitCodeProcess.restype=w.BOOL
    k.CloseHandle.argtypes=[w.HANDLE];k.CloseHandle.restype=w.BOOL
    handle=k.OpenProcess(0x1000,False,pid) # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle:return False
    try:
        result=w.DWORD()
        return bool(k.GetExitCodeProcess(handle,c.byref(result))) and result.value==259
    finally:k.CloseHandle(handle)

class TestCapture(unittest.TestCase):
    def invoke(self,root,raw,*args):
        replay=root/'stream';replay.write_text(raw)
        return subprocess.run([sys.executable,str(HERE/'plus-capture'),'--out',str(root/'result.csv'),'--replay',str(replay),*map(str,args)],capture_output=True,timeout=5)
    def test_replay(self):
        with tempfile.TemporaryDirectory() as td:
            p=pathlib.Path(td);self.assertEqual(self.invoke(p,frame()).returncode,0)
            rows=(p/'result.csv').read_text().splitlines();self.assertEqual(len(rows),217);self.assertEqual(rows[0],'time,position,output')
            self.assertNotEqual(self.invoke(p,frame()).returncode,0) # never clobber
    def test_chunks_and_bad_frames(self):
        f=capture.Frame()
        for i in range(0,len(frame()),17):f.feed(frame().encode('ascii')[i:i+17])
        self.assertEqual(len(f.csv().splitlines()),217)
        for value in [frame().replace('PT1,20,','PT1,21,'),frame().replace('PT1,END,216',''),frame().replace('PT1,END,216','PT1,END,215'),frame().replace('PT1,BEGIN,216','PT1,ABORT'),frame().replace('PT1,0,0,0.00000,0','PT1,0,0,NaN,0')]:
            with tempfile.TemporaryDirectory() as td:
                p=pathlib.Path(td);self.assertNotEqual(self.invoke(p,value).returncode,0);self.assertFalse((p/'result.csv').exists())
    def test_port_validation(self):
        for platform,port in [('win32','COM10'),('linux','/dev/ttyACM1'),('darwin','/dev/cu.usbmodem123')]:
            self.assertEqual(capture.command_for('pros','',platform)[-1],'v5')
            self.assertEqual(capture.command_for('pros',port,platform)[-1],port)
            for other in ['--raw','../../file','COM5 & dir','COM0','/dev/serial/by-id/..']:
                with self.assertRaises(capture.CaptureError):capture.command_for('pros',other,platform)
    def test_native_console_mock(self):
        with tempfile.TemporaryDirectory() as td:
            root=pathlib.Path(td);mock=root/'fake-pros.py'; pid=root/'pid'
            mock.write_text(
                'import os,sys,time,pathlib\n'
                'if os.name=="nt":\n import ctypes as c;assert c.windll.kernel32.GetConsoleCP()!=0, "PROS requires attached console"\n'
                'else:\n assert os.isatty(0) and os.isatty(1)\n'
                'assert sys.argv[1:]==["terminal","--no-banner","--backend","solo","v5"]\n'
                f'pathlib.Path({str(pid)!r}).write_text(str(os.getpid()))\n'
                f'print({frame()!r},flush=True)\n'
                'time.sleep(15)\n'
            )
            cmd=[sys.executable,str(mock),*capture.command_for('pros','')[1:]]
            text=capture.capture_command(cmd,6)
            self.assertEqual(len(text.splitlines()),217)
            self.assertFalse(pid_alive(int(pid.read_text())))
    def test_cancel_does_not_leave_terminal(self):
        with tempfile.TemporaryDirectory() as td:
            root=pathlib.Path(td);mock=root/'fake-pros.py';pid=root/'pid';cancel=root/'cancel'
            mock.write_text('import os,time,pathlib\n'+f'pathlib.Path({str(pid)!r}).write_text(str(os.getpid()))\n'+'time.sleep(30)\n')
            def signal_after_start():
                for _ in range(100):
                    if pid.exists():
                        cancel.touch();return
                    time.sleep(.03)
                cancel.touch()
            t=threading.Thread(target=signal_after_start);t.start()
            with self.assertRaises(KeyboardInterrupt):capture.capture_command([sys.executable,str(mock)],8,cancel)
            t.join(timeout=4);self.assertTrue(pid.exists());self.assertFalse(pid_alive(int(pid.read_text())))
    def test_timeout_and_replayed_cancel(self):
        with tempfile.TemporaryDirectory() as td:
            root=pathlib.Path(td);cancel=root/'cancel'
            # An idle child must terminate, not hang after a dead serial connection.
            with self.assertRaises(capture.CaptureError):capture.capture_command([sys.executable,'-c','import time; time.sleep(20)'],.45)
            cancel.touch()
            r=self.invoke(root,frame(),'--cancel-file',cancel)
            self.assertEqual(r.returncode,130);self.assertFalse((root/'result.csv').exists())
if __name__=='__main__':unittest.main()
