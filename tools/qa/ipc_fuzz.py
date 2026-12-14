# QA helper: throws malformed, oversized and slow-client input at the daemon's
# control socket and checks that it still answers `ping` afterwards.
# Usage: XDG_RUNTIME_DIR=<runtime dir of the daemon> python3 tools/qa/ipc_fuzz.py
import socket,os,sys,time,json
p=os.environ['XDG_RUNTIME_DIR']+'/sonolux/sonolux.sock'
def conn():
    s=socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(p); return s
def rt(data, read=True):
    s=conn(); s.sendall(data)
    out=b''
    if read:
        try: out=s.recv(65536)
        except Exception as e: out=repr(e).encode()
    s.close(); return out[:200]
def alive():
    s=conn(); s.sendall(b'{"v":1,"id":1,"request":{"type":"ping"}}\n'); r=s.recv(1000); s.close(); return r
print('ping',alive())
tests={
 'garbage':b'\x00\xff\xfe garbage\n',
 'badjson':b'{"v":1,\n',
 'unknownreq':b'{"v":1,"id":2,"request":{"type":"nope"}}\n',
 'wrongver':b'{"v":99,"id":3,"request":{"type":"ping"}}\n',
 'empty':b'\n\n\n',
 'extra':b'{"v":1,"id":4,"request":{"type":"ping"},"zzz":1}\n',
 'unicode':'{"v":1,"id":5,"request":{"type":"set_preset","preset":"é😀","instance":null}}\n'.encode(),
 'batch':b'{"v":1,"id":6,"request":{"type":"ping"}}\n'*50,
}
for k,v in tests.items(): print(k, rt(v)); print('  alive',alive())
# oversized line no newline
t=time.time(); s=conn(); 
try:
    for i in range(200): s.sendall(b'A'*1024*1024)
except Exception as e: print('big send stopped',i,repr(e))
try: print('big resp',s.recv(1000))
except Exception as e: print('big recv',repr(e))
s.close(); print('big took',time.time()-t); print('alive',alive())
# oversized valid-ish with newline
s=conn()
try: s.sendall(b'{"v":1,"id":7,"request":{"type":"set_preset","preset":"'+b'a'*50_000_000+b'"}}\n'); print('50MB',s.recv(300))
except Exception as e: print('50MB',repr(e))
s.close(); print('alive',alive())
# idle connections (slowloris)
ss=[]
for i in range(300):
    try: ss.append(conn())
    except Exception as e: print('conn fail',i,e); break
print('open',len(ss)); print('alive w/ idle', alive()[:40])
for s in ss: s.close()
print('alive', alive())
# half-written then close
s=conn(); s.sendall(b'{"v":1,"id":8,'); time.sleep(.2); s.close(); print('alive',alive())
# slow client subscribe never reading
s=conn(); s.sendall(b'{"v":1,"id":9,"request":{"type":"subscribe","levels":true}}\n'); time.sleep(8); print('alive with stuck subscriber',alive()[:40]); s.close()
