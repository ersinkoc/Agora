# Hub start (ADR-0022: hub cold start <= 500 ms): the time from spawning `agora hub run` to its first answer over HTTPS, on a new hub dir
# (identity and certificate made) and on an existing one, seven rounds. An empty hub: the replay of a large event log is measured apart.
#   python3 scripts/perf-hub-start.py [path of agora; default ~/.cache/agt-perf-target/release-lto/agora]
import subprocess,time,socket,ssl,sys,os,shutil,tempfile,statistics
T=sys.argv[1] if len(sys.argv)>1 else os.path.expanduser('~/.cache/agt-perf-target/release-lto/agora')
def free():
    s=socket.socket(); s.bind(('127.0.0.1',0)); p=s.getsockname()[1]; s.close(); return p
def run(d):
    port=free(); t0=time.perf_counter()
    p=subprocess.Popen([T,'hub','run','--listen',f'127.0.0.1:{port}','--hub-dir',d],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,env={'HOME':d,'PATH':'/usr/bin:/bin','TMPDIR':d})
    ctx=ssl.create_default_context(); ctx.check_hostname=False; ctx.verify_mode=ssl.CERT_NONE
    conn=None
    while time.perf_counter()-t0<20:
        try:
            s=socket.create_connection(('127.0.0.1',port),timeout=0.2)
            w=ctx.wrap_socket(s,server_hostname='localhost'); w.sendall(b'GET / HTTP/1.0\r\nHost: localhost\r\n\r\n'); r=w.recv(64); w.close()
            if r.startswith(b'HTTP/'): conn=time.perf_counter()-t0; break
        except Exception: time.sleep(0.002)
    p.terminate(); p.wait(); return conn*1000 if conn else None
cold=[];warm=[]
for i in range(7):
    d=tempfile.mkdtemp(prefix='hs',dir=os.path.expanduser('~/.cache/tmp')); cold.append(run(d)); warm.append(run(d)); warm.append(run(d)); shutil.rmtree(d,ignore_errors=True)
f=lambda x:f"median {statistics.median(x):.0f} ms, min {min(x):.0f}, max {max(x):.0f} (n={len(x)})"
print('hub first start (new hub dir):',f(cold)); print('hub restart (existing dir):',f(warm))
